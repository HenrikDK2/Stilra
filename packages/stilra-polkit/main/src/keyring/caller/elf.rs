//! Minimal ELF64 dynamic-section parser for computing a Nix store runtime closure.

use std::{
    collections::{BTreeSet, VecDeque},
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

const MAX_ELF_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ELF_CLOSURE_FILES: usize = 256;

pub(super) struct ElfDynamic {
    pub(super) interp: Option<PathBuf>,
    pub(super) needed: Vec<String>,
    pub(super) runpaths: Vec<PathBuf>,
}

pub(super) fn nix_store_root(path: &Path) -> Option<PathBuf> {
    let mut comps = path.components();
    if comps.next() != Some(Component::RootDir) {
        return None;
    }
    if comps.next() != Some(Component::Normal("nix".as_ref())) {
        return None;
    }
    if comps.next() != Some(Component::Normal("store".as_ref())) {
        return None;
    }
    let Component::Normal(entry) = comps.next()? else {
        return None;
    };
    Some(Path::new("/nix/store").join(entry))
}

fn read_u16_le(bytes: &[u8], off: usize) -> Option<u16> {
    let slice: [u8; 2] = bytes.get(off..off.checked_add(2)?)?.try_into().ok()?;
    Some(u16::from_le_bytes(slice))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    let slice: [u8; 4] = bytes.get(off..off.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_le_bytes(slice))
}

fn read_u64_le(bytes: &[u8], off: usize) -> Option<u64> {
    let slice: [u8; 8] = bytes.get(off..off.checked_add(8)?)?.try_into().ok()?;
    Some(u64::from_le_bytes(slice))
}

fn read_cstr(bytes: &[u8], off: usize) -> Option<&str> {
    let tail = bytes.get(off..)?;
    let end = tail.iter().position(|&b| b == 0)?;
    std::str::from_utf8(&tail[..end]).ok()
}

fn expand_origin(entry: &str, origin: &Path) -> Option<PathBuf> {
    let origin_str = origin.to_str()?;
    let expanded = entry
        .replace("$ORIGIN", origin_str)
        .replace("${ORIGIN}", origin_str);
    let path = PathBuf::from(expanded);
    path.is_absolute().then_some(path)
}

fn parse_elf64_dyn_section(
    bytes: &[u8],
    loads: &[(u64, u64, u64)],
    dyn_off: u64,
    dyn_sz: u64,
    origin: &Path,
) -> Option<(Vec<String>, Vec<PathBuf>)> {
    let start = usize::try_from(dyn_off).ok()?;
    let len = usize::try_from(dyn_sz).ok()?;
    let count = (len / 16).min(4096);
    let mut needed_offs = Vec::new();
    let mut strtab_vaddr = None;
    let mut rpath_off = None;
    let mut runpath_off = None;

    for i in 0..count {
        let off = start.checked_add(i.checked_mul(16)?)?;
        let tag = read_u64_le(bytes, off)? as i64;
        let val = read_u64_le(bytes, off.checked_add(8)?)?;
        match tag {
            0 => break, // DT_NULL
            1 => needed_offs.push(val),
            5 => strtab_vaddr = Some(val),
            15 => rpath_off = Some(val),
            29 => runpath_off = Some(val),
            _ => {}
        }
    }

    let mut needed = Vec::new();
    let mut runpaths = Vec::new();
    let Some(vaddr) = strtab_vaddr else {
        return Some((needed, runpaths));
    };
    let strtab_off = loads
        .iter()
        .find_map(|&(pv, po, pfs)| {
            let delta = vaddr.checked_sub(pv)?;
            (delta < pfs).then_some(po.checked_add(delta)?)
        })
        .and_then(|o| usize::try_from(o).ok())?;

    for off in needed_offs {
        let s_off = strtab_off.checked_add(usize::try_from(off).ok()?)?;
        needed.push(read_cstr(bytes, s_off)?.to_owned());
    }
    // DT_RUNPATH takes precedence over DT_RPATH when present.
    if let Some(rp_off) = runpath_off.or(rpath_off) {
        let s_off = strtab_off.checked_add(usize::try_from(rp_off).ok()?)?;
        for dir in read_cstr(bytes, s_off)?
            .split(':')
            .filter(|s| !s.is_empty())
        {
            if let Some(path) = expand_origin(dir, origin) {
                runpaths.push(path);
            }
        }
    }
    Some((needed, runpaths))
}

/// Parse `PT_INTERP` and `PT_DYNAMIC` (`DT_NEEDED`, `DT_RUNPATH`, `DT_RPATH`)
/// from a 64-bit little-endian ELF binary without `unsafe`.
pub(super) fn parse_elf64_dynamic(bytes: &[u8], origin: &Path) -> Option<ElfDynamic> {
    if bytes.get(0..4)? != b"\x7fELF" || *bytes.get(4)? != 2 || *bytes.get(5)? != 1 {
        return None;
    }
    let phoff = usize::try_from(read_u64_le(bytes, 32)?).ok()?;
    let phentsize = usize::from(read_u16_le(bytes, 54)?);
    let phnum = usize::from(read_u16_le(bytes, 56)?);
    if phentsize < 56 || phnum > 256 {
        return None;
    }

    let mut loads: Vec<(u64, u64, u64)> = Vec::new();
    let mut interp = None;
    let mut dynamic = None;

    for i in 0..phnum {
        let base = phoff.checked_add(i.checked_mul(phentsize)?)?;
        let p_type = read_u32_le(bytes, base)?;
        let p_offset = read_u64_le(bytes, base.checked_add(8)?)?;
        let p_vaddr = read_u64_le(bytes, base.checked_add(16)?)?;
        let p_filesz = read_u64_le(bytes, base.checked_add(32)?)?;
        match p_type {
            1 => loads.push((p_vaddr, p_offset, p_filesz)), // PT_LOAD
            2 => dynamic = Some((p_offset, p_filesz)),      // PT_DYNAMIC
            3 => {
                let start = usize::try_from(p_offset).ok()?;
                let len = usize::try_from(p_filesz).ok()?;
                let raw = bytes.get(start..start.checked_add(len)?)?;
                let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
                let path = PathBuf::from(std::str::from_utf8(&raw[..end]).ok()?);
                if path.is_absolute() {
                    interp = Some(path);
                }
            }
            _ => {}
        }
    }

    let (needed, runpaths) = match dynamic {
        Some((dyn_off, dyn_sz)) => parse_elf64_dyn_section(bytes, &loads, dyn_off, dyn_sz, origin)?,
        None => (Vec::new(), Vec::new()),
    };

    Some(ElfDynamic {
        interp,
        needed,
        runpaths,
    })
}

pub(super) fn read_elf_capped(path: &Path) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(MAX_ELF_BYTES.saturating_add(1))
        .read_to_end(&mut buf)
        .ok()?;
    (buf.len() as u64 <= MAX_ELF_BYTES).then_some(buf)
}

/// Compute the transitive set of `/nix/store/<pkg>` roots reachable from
/// `exe_path`'s own ELF `PT_INTERP`, `DT_RUNPATH`/`DT_RPATH`, and `DT_NEEDED`.
pub(super) fn elf_nix_store_closure(open_exe: &Path, exe_path: &Path) -> Option<BTreeSet<PathBuf>> {
    let mut allowed_roots = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut queue: VecDeque<(PathBuf, PathBuf)> = VecDeque::new();

    if let Some(root) = nix_store_root(exe_path) {
        allowed_roots.insert(root);
    }
    visited.insert(exe_path.to_path_buf());
    queue.push_back((open_exe.to_path_buf(), exe_path.to_path_buf()));

    while let Some((open_path, logical_path)) = queue.pop_front() {
        let bytes = read_elf_capped(&open_path)?;
        let origin = logical_path.parent()?;
        let elf = parse_elf64_dynamic(&bytes, origin)?;

        if let Some(interp) = elf.interp {
            let resolved = fs::canonicalize(&interp).unwrap_or(interp);
            if let Some(root) = nix_store_root(&resolved) {
                allowed_roots.insert(root);
            }
            if visited.len() < MAX_ELF_CLOSURE_FILES && visited.insert(resolved.clone()) {
                queue.push_back((resolved.clone(), resolved));
            }
        }

        for dir in &elf.runpaths {
            if let Some(root) = nix_store_root(dir) {
                allowed_roots.insert(root);
            }
        }

        for soname in &elf.needed {
            if soname.contains('/') {
                continue;
            }
            for dir in &elf.runpaths {
                let candidate = dir.join(soname);
                if let Ok(resolved) = fs::canonicalize(&candidate) {
                    if let Some(root) = nix_store_root(&resolved) {
                        allowed_roots.insert(root);
                    }
                    if visited.len() < MAX_ELF_CLOSURE_FILES && visited.insert(resolved.clone()) {
                        queue.push_back((resolved.clone(), resolved));
                    }
                    break;
                }
            }
        }
    }

    Some(allowed_roots)
}
