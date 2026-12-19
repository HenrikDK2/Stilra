//! Executable memory-mapping verification against `/proc/<pid>/maps`.

use std::{
    collections::BTreeSet,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use super::{
    elf::{elf_nix_store_closure, nix_store_root},
    trusted_ancestors, trusted_ancestors_strict,
};

/// Reject processes with untrusted executable mappings (e.g. `LD_PRELOAD` even
/// from a user-added `/nix/store` path, `memfd`, anonymous `PROT_EXEC`,
/// writable+executable pages, or mismatched `dev`/`inode`).
pub(super) fn trusted_maps(pid: u32, exe_path: &Path) -> bool {
    let allowed_nix_roots = if exe_path.starts_with("/nix/store/") {
        let Some(roots) =
            elf_nix_store_closure(&PathBuf::from(format!("/proc/{pid}/exe")), exe_path)
        else {
            return false;
        };
        roots
    } else {
        BTreeSet::new()
    };
    fs::read_to_string(format!("/proc/{pid}/maps")).is_ok_and(|maps| {
        maps_are_trusted(&maps, |path, dev, inode| {
            trusted_mapped_file(path, dev, inode, &allowed_nix_roots)
        })
    })
}

/// Encode `major:minor` (hex, as shown in `/proc/{pid}/maps`) into Linux
/// `st_dev` (`MetadataExt::dev()`).
pub(super) fn parse_dev(dev: &str) -> Option<u64> {
    let (maj, min) = dev.split_once(':')?;
    let major = u64::from_str_radix(maj, 16).ok()?;
    let minor = u64::from_str_radix(min, 16).ok()?;
    Some(
        (minor & 0xff)
            | ((major & 0xfff) << 8)
            | ((minor & !0xff) << 12)
            | ((major & !0xfff) << 32),
    )
}

pub(super) fn parse_map_line(line: &str) -> Option<(&str, u64, u64, &str)> {
    let mut parts = line.split_ascii_whitespace();
    let _addr = parts.next()?;
    let perms = parts.next()?;
    let _offset = parts.next()?;
    let dev_str = parts.next()?;
    let dev = parse_dev(dev_str)?;
    let inode_str = parts.next()?;
    let inode: u64 = inode_str.parse().ok()?;
    let rest_offset = (inode_str.as_ptr() as usize)
        .checked_sub(line.as_ptr() as usize)?
        .checked_add(inode_str.len())?;
    let path = line.get(rest_offset..)?.trim_start();
    Some((perms, dev, inode, path))
}

pub(super) fn maps_are_trusted(
    maps: &str,
    mut verify_file: impl FnMut(&Path, u64, u64) -> bool,
) -> bool {
    let mut saw_file_exec = false;
    for line in maps.lines() {
        let Some((perms, dev, inode, path)) = parse_map_line(line) else {
            return false;
        };
        if !perms.contains('x') {
            continue;
        }
        // Neither gnome-keyring-daemon nor gcr-ssh-agent needs writable code pages.
        if perms.contains('w') {
            return false;
        }
        if matches!(path, "[vdso]" | "[vsyscall]") {
            if dev != 0 || inode != 0 {
                return false;
            }
            continue;
        }
        if path.is_empty() || inode == 0 || path.ends_with(" (deleted)") {
            return false;
        }
        let file = Path::new(path);
        if !file.is_absolute() || !verify_file(file, dev, inode) {
            return false;
        }
        saw_file_exec = true;
    }
    saw_file_exec
}

pub(super) fn trusted_mapped_file(
    path: &Path,
    dev: u64,
    inode: u64,
    allowed_nix_roots: &BTreeSet<PathBuf>,
) -> bool {
    if path.starts_with("/nix/store/") {
        let Some(root) = nix_store_root(path) else {
            return false;
        };
        // On NixOS any user can add root-owned 0444 files to /nix/store via
        // nix-daemon (`nix store add-file`). Only allow store paths reachable
        // from the executable's own ELF runtime closure.
        if !allowed_nix_roots.contains(&root) || !trusted_ancestors(path) {
            return false;
        }
    } else if !trusted_ancestors_strict(path) {
        return false;
    }
    fs::symlink_metadata(path).is_ok_and(|meta| {
        meta.is_file()
            && meta.uid() == 0
            && meta.mode() & 0o022 == 0
            && meta.dev() == dev
            && meta.ino() == inode
    })
}
