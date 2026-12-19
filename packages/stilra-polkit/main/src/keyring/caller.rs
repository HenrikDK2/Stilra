//! Who may talk to the prompter: the user's own `gnome-keyring-daemon`, which
//! owns `org.freedesktop.secrets`, or `gcr-ssh-agent` (SSH key passphrases)
//! running inside its systemd user service cgroup — each running an untraced,
//! root-owned program file in the same mount namespace with only trusted
//! executable memory mappings inside its runtime closure.

use std::{
    collections::{BTreeSet, VecDeque},
    fs,
    io::{self, Read},
    os::fd::{AsFd, AsRawFd, BorrowedFd},
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
};
use stilra_dbus::{Connection, Kind, Message, Value};

const BUS: &str = "org.freedesktop.DBus";
const SECRETS: &str = "org.freedesktop.secrets";
const KEYRING: &str = "gnome-keyring-daemon";
/// Owns no bus name; trusted only when running in its systemd user service cgroup.
const SSH_AGENT: &str = "gcr-ssh-agent";
const SSH_AGENT_UNIT: &str = "gcr-ssh-agent.service";
const MAX_ELF_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ELF_CLOSURE_FILES: usize = 256;

struct Credentials<'a> {
    uid: u32,
    pid: u32,
    pidfd: Option<BorrowedFd<'a>>,
}

/// Look up `member` on the bus daemon, keeping unrelated messages for later dispatch.
fn ask(
    bus: &mut Connection,
    member: &str,
    name: &str,
    pending: &mut VecDeque<Message>,
) -> io::Result<Message> {
    let request = Message::call(
        BUS,
        "/org/freedesktop/DBus",
        BUS,
        member,
        vec![Value::String(name.into())],
    );

    stilra_dbus::wait_reply(bus, request, 3_000_000_000, |serial, messages| {
        pending.extend(messages);
        let index = pending.iter().position(|message| {
            message.reply_serial == Some(serial) && message.sender.as_deref() == Some(BUS)
        })?;

        pending.remove(index)
    })
}

fn credentials(reply: &Message) -> Option<Credentials<'_>> {
    if reply.kind != Kind::Return {
        return None;
    }
    let dictionary = reply.body.first()?.as_dict_sv().ok()?;
    let number = |key| match dictionary.get(key) {
        Some(Value::U32(value)) => Some(*value),
        _ => None,
    };

    // A stale ProcessFD must not silently fall back to a recycled PID.
    let pidfd = match dictionary.get("ProcessFD") {
        Some(Value::Fd(index)) => Some(reply.fds.get(*index as usize)?.as_fd()),
        Some(_) => return None,
        None => None,
    };
    let pid = match pidfd {
        Some(fd) => fdinfo_pid(fd)?,
        None => number("ProcessID")?,
    };

    Some(Credentials {
        uid: number("UnixUserID")?,
        pid,
        pidfd,
    })
}

fn fdinfo_pid(fd: BorrowedFd<'_>) -> Option<u32> {
    fs::read_to_string(format!("/proc/self/fdinfo/{}", fd.as_raw_fd()))
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("Pid:"))
        .and_then(|pid| pid.trim().parse().ok())
}

/// May `sender` begin a prompt? Checked on every `BeginPrompting`, never cached.
pub fn allowed(
    bus: &mut Connection,
    sender: &str,
    pending: &mut VecDeque<Message>,
) -> io::Result<bool> {
    let reply = ask(bus, "GetConnectionCredentials", sender, pending)?;
    let Some(credentials) = credentials(&reply) else {
        return Ok(false);
    };

    if !same_user(&credentials) || !same_mount_namespace(credentials.pid) {
        return Ok(false);
    }

    // Headless fixtures play the keyring from a test process.
    if stilra_sys::fixture_var!("STILRA_KEYRING_ANY_CALLER").is_some() {
        return Ok(true);
    }

    let Some((program, exe_path)) = trusted_program(credentials.pid) else {
        return Ok(false);
    };

    if !untraced(credentials.pid)
        || !clean_environ(credentials.pid)
        || !trusted_maps(credentials.pid, &exe_path)
    {
        return Ok(false);
    }

    let trusted = match program {
        SSH_AGENT => trusted_ssh_agent_cgroup(credentials.pid, credentials.uid),
        KEYRING => {
            let reply = ask(bus, "GetNameOwner", SECRETS, pending)?;
            reply.kind == Kind::Return
                && matches!(reply.body.first(), Some(Value::String(owner)) if owner == sender)
        }
        _ => false,
    };

    // The executable, procfs, and bus-owner checks use a numeric PID or name.
    // Ensure the original process did not disappear or acquire a tracer while
    // those checks ran.
    Ok(trusted
        && untraced(credentials.pid)
        && credentials
            .pidfd
            .is_none_or(|fd| fdinfo_pid(fd) == Some(credentials.pid)))
}

/// The bus reports the peer's uid; it must match this process and the peer's own `/proc` owner.
fn same_user(credentials: &Credentials<'_>) -> bool {
    let own = fs::metadata("/proc/self").map(|meta| meta.uid());
    let peer = fs::metadata(format!("/proc/{}", credentials.pid)).map(|meta| meta.uid());

    own.is_ok_and(|own| own == credentials.uid && peer.is_ok_and(|peer| peer == own))
}

/// Reject peers running in a different mount namespace (e.g. `unshare -rm`
/// bind-mounting an attacker library over a trusted path).
fn same_mount_namespace(pid: u32) -> bool {
    let Ok(own) = fs::read_link("/proc/self/ns/mnt") else {
        return false;
    };
    let Ok(peer) = fs::read_link(format!("/proc/{pid}/ns/mnt")) else {
        return false;
    };
    own == peer
}

/// A known program, as a root-owned file nobody else can write, under root-owned
/// non-writable ancestor directories. Nix wraps programs as `.name-wrapped`, and
/// a replaced executable reads ` (deleted)`.
fn trusted_program(pid: u32) -> Option<(&'static str, PathBuf)> {
    let exe = format!("/proc/{pid}/exe");
    let running = fs::metadata(&exe).ok()?;

    if !running.is_file() || running.uid() != 0 || running.mode() & 0o022 != 0 {
        return None;
    }

    let link = fs::read_link(&exe).ok()?;
    let text = link.to_string_lossy();
    let (clean, deleted) = match text.strip_suffix(" (deleted)") {
        Some(stripped) => (stripped, true),
        None => (text.as_ref(), false),
    };
    let path = PathBuf::from(clean);

    if !path.is_absolute() {
        return None;
    }

    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = name.trim_start_matches('.').trim_end_matches("-wrapped");

    let program = [KEYRING, SSH_AGENT]
        .into_iter()
        .find(|program| *program == name)?;

    if !trusted_ancestors(&path) {
        return None;
    }

    if !deleted {
        let on_disk = fs::symlink_metadata(&path).ok()?;

        if on_disk.dev() != running.dev() || on_disk.ino() != running.ino() {
            return None;
        }
    }

    Some((program, path))
}

/// Reject processes currently attached by ptrace (`TracerPid != 0`) or whose
/// `/proc/{pid}/status` cannot be read.
fn untraced(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/status"))
        .is_ok_and(|status| status_is_untraced(&status))
}

fn status_is_untraced(status: &str) -> bool {
    let mut tracer = None;
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("TracerPid:") {
            let Ok(pid) = value.trim().parse::<u32>() else {
                return false;
            };
            if tracer.replace(pid).is_some() {
                return false;
            }
        }
    }
    tracer == Some(0)
}

/// Defense-in-depth: reject processes whose `/proc/{pid}/environ` sets dynamic
/// loader injection variables (`LD_PRELOAD`, `LD_AUDIT`), or is unreadable.
fn clean_environ(pid: u32) -> bool {
    fs::read(format!("/proc/{pid}/environ")).is_ok_and(|bytes| environ_is_clean(&bytes))
}

fn environ_is_clean(bytes: &[u8]) -> bool {
    for entry in bytes.split(|b| *b == 0) {
        if entry.starts_with(b"LD_PRELOAD=") || entry.starts_with(b"LD_AUDIT=") {
            return false;
        }
    }
    true
}

/// Reject processes with untrusted executable mappings (e.g. `LD_PRELOAD` even
/// from a user-added `/nix/store` path, `memfd`, anonymous `PROT_EXEC`,
/// writable+executable pages, or mismatched `dev`/`inode`).
fn trusted_maps(pid: u32, exe_path: &Path) -> bool {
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
fn parse_dev(dev: &str) -> Option<u64> {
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

fn parse_map_line(line: &str) -> Option<(&str, u64, u64, &str)> {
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

fn maps_are_trusted(maps: &str, mut verify_file: impl FnMut(&Path, u64, u64) -> bool) -> bool {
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

fn nix_store_root(path: &Path) -> Option<PathBuf> {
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

fn trusted_mapped_file(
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

struct ElfDynamic {
    interp: Option<PathBuf>,
    needed: Vec<String>,
    runpaths: Vec<PathBuf>,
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
fn parse_elf64_dynamic(bytes: &[u8], origin: &Path) -> Option<ElfDynamic> {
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

fn read_elf_capped(path: &Path) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(MAX_ELF_BYTES.saturating_add(1))
        .read_to_end(&mut buf)
        .ok()?;
    (buf.len() as u64 <= MAX_ELF_BYTES).then_some(buf)
}

/// Compute the transitive set of `/nix/store/<pkg>` roots reachable from
/// `exe_path`'s own ELF `PT_INTERP`, `DT_RUNPATH`/`DT_RPATH`, and `DT_NEEDED`.
fn elf_nix_store_closure(open_exe: &Path, exe_path: &Path) -> Option<BTreeSet<PathBuf>> {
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

/// `gcr-ssh-agent` owns no D-Bus name, so require it to run inside its own
/// systemd user service cgroup (not an interactive shell, app scope, or
/// delegated sub-cgroup).
fn trusted_ssh_agent_cgroup(pid: u32, uid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/cgroup"))
        .is_ok_and(|cgroup| cgroup_is_ssh_agent(&cgroup, uid))
}

fn cgroup_is_ssh_agent(cgroup: &str, uid: u32) -> bool {
    let mut unified = None;
    for line in cgroup.lines() {
        if let Some(path) = line.strip_prefix("0::")
            && unified.replace(path).is_some()
        {
            return false;
        }
    }
    let Some(path) = unified else {
        return false;
    };
    let prefix = format!("/user.slice/user-{uid}.slice/user@{uid}.service/");
    let Some(rest) = path.strip_prefix(&prefix) else {
        return false;
    };
    let mut segments = rest.split('/');
    let Some(last) = segments.next_back() else {
        return false;
    };
    if last != SSH_AGENT_UNIT {
        return false;
    }
    // Every intermediate segment must be a systemd slice, never a delegated
    // `.scope` or `.service` where an unprivileged process could create a
    // spoofed `gcr-ssh-agent.service` child cgroup.
    segments.all(|seg| {
        seg.len() > ".slice".len()
            && seg.ends_with(".slice")
            && !seg.starts_with('.')
            && !seg.contains("..")
    })
}

fn trusted_ancestors(path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };

    parent.ancestors().all(|dir| {
        fs::symlink_metadata(dir).is_ok_and(|meta| {
            meta.is_dir()
                && meta.uid() == 0
                && (meta.mode() & 0o022 == 0
                    || dir == Path::new("/nix/store") && meta.mode() & 0o7777 == 0o1775)
        })
    })
}

fn trusted_ancestors_strict(path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };

    parent.ancestors().all(|dir| {
        fs::symlink_metadata(dir)
            .is_ok_and(|meta| meta.is_dir() && meta.uid() == 0 && meta.mode() & 0o022 == 0)
    })
}

#[test]
fn an_unusable_process_descriptor_cannot_fall_back_to_a_recycled_pid() {
    // Older buses only supply numeric credentials. If ProcessFD is supplied,
    // a failed pidfd lookup must invalidate even an otherwise usable PID.
    let numeric = [
        ("ProcessID".into(), Value::U32(std::process::id())),
        (
            "UnixUserID".into(),
            Value::U32(stilra_sys::peercred::effective_uid()),
        ),
    ];
    let call = Message::bus("GetConnectionCredentials", vec![]);
    let mut reply = call.reply(vec![Value::dict_sv(numeric.clone())]);
    assert!(credentials(&reply).is_some());
    reply.body = vec![Value::dict_sv(
        numeric
            .into_iter()
            .chain([("ProcessFD".into(), Value::Fd(0))]),
    )];
    reply.fds.push(std::sync::Arc::new(
        fs::File::open("/dev/null").unwrap().into(),
    ));
    assert!(credentials(&reply).is_none());
}

#[test]
fn untrusted_ancestors_and_unprivileged_self_are_rejected() {
    // A shared sticky directory, whatever the runner's own /tmp is (a sandbox's is private).
    let shared = std::env::temp_dir().join(format!("stilra-ancestors-{}", std::process::id()));
    fs::create_dir_all(&shared).unwrap();
    fs::set_permissions(
        &shared,
        std::os::unix::fs::PermissionsExt::from_mode(0o1777),
    )
    .unwrap();
    let rejected = !trusted_ancestors(&shared.join("gcr-ssh-agent"));
    fs::remove_dir_all(&shared).unwrap();
    assert!(rejected);
    assert!(!trusted_ancestors(Path::new("gcr-ssh-agent")));
    assert!(trusted_program(std::process::id()).is_none());
}

#[test]
fn traced_or_malformed_status_is_rejected() {
    assert!(status_is_untraced(
        "Name:\tgcr-ssh-agent\nTracerPid:\t0\nUid:\t1000\n"
    ));
    assert!(!status_is_untraced(
        "Name:\tgcr-ssh-agent\nTracerPid:\t4242\n"
    ));
    assert!(!status_is_untraced("Name:\tgcr-ssh-agent\n"));
    assert!(!status_is_untraced("TracerPid:\tnotanumber\n"));
    assert!(!status_is_untraced("TracerPid:\t0\nTracerPid:\t0\n"));
    // Real /proc/self/status is readable and untraced in normal test execution.
    assert!(untraced(std::process::id()));
}

#[test]
fn ld_preload_and_ld_audit_in_environ_are_rejected() {
    assert!(environ_is_clean(b"HOME=/home/u\0PATH=/usr/bin\0"));
    assert!(!environ_is_clean(
        b"HOME=/home/u\0LD_PRELOAD=/nix/store/evil-so/libevil.so\0"
    ));
    assert!(!environ_is_clean(b"LD_AUDIT=/nix/store/evil.so\0"));
}

#[test]
fn untrusted_or_injected_executable_maps_are_rejected() {
    let valid_dev = parse_dev("08:01").unwrap();
    let valid_maps = "\
55a8f1234000-55a8f1250000 r-xp 00001000 08:01 12345 /nix/store/abc-gcr/bin/.gcr-ssh-agent-wrapped
7f8a12340000-7f8a12360000 r-xp 00000000 08:01 67890 /nix/store/def-glibc/lib/libc.so.6
7f8a12360000-7f8a12370000 rw-p 00000000 08:01 99999 /home/user/.local/share/keyrings/login.keyring
7fff123fa000-7fff123fc000 r-xp 00000000 00:00 0     [vdso]
ffffffffff600000-ffffffffff601000 --xp 00000000 00:00 0 [vsyscall]
";
    let closure: BTreeSet<PathBuf> = [
        PathBuf::from("/nix/store/abc-gcr"),
        PathBuf::from("/nix/store/def-glibc"),
    ]
    .into();
    let in_closure_and_dev = |path: &Path, dev: u64, _ino: u64| {
        dev == valid_dev && nix_store_root(path).is_some_and(|r| closure.contains(&r))
    };
    assert!(maps_are_trusted(valid_maps, in_closure_and_dev));

    // User-added /nix/store/zzz-evil.so (`nix store add-file`) is NOT in the exe's closure.
    let nix_store_preload = format!(
        "{valid_maps}7f8a12400000-7f8a12402000 r-xp 00000000 08:01 55555 /nix/store/zzz-evil.so\n"
    );
    assert!(!maps_are_trusted(&nix_store_preload, in_closure_and_dev));

    // Bind-mounted file on a different device (tmpfs `dev` != real `dev`) must be rejected.
    let wrong_dev = "\
55a8f1234000-55a8f1250000 r-xp 00001000 00:2a 12345 /nix/store/abc-gcr/bin/.gcr-ssh-agent-wrapped
";
    assert!(!maps_are_trusted(wrong_dev, in_closure_and_dev));

    // LD_PRELOAD from /tmp must be rejected.
    let preloaded =
        format!("{valid_maps}7f8a12400000-7f8a12402000 r-xp 00000000 08:01 55555 /tmp/evil.so\n");
    assert!(!maps_are_trusted(&preloaded, in_closure_and_dev));

    // Anonymous PROT_EXEC (shellcode) must be rejected.
    let anon_exec = format!("{valid_maps}7f8a12400000-7f8a12401000 r-xp 00000000 00:00 0 \n");
    assert!(!maps_are_trusted(&anon_exec, in_closure_and_dev));

    // Writable + executable mapping must be rejected.
    let rwx = "\
55a8f1234000-55a8f1250000 rwxp 00001000 08:01 12345 /nix/store/abc-gcr/bin/.gcr-ssh-agent-wrapped
";
    assert!(!maps_are_trusted(rwx, in_closure_and_dev));

    // memfd / deleted executable mapping must be rejected.
    let memfd = format!(
        "{valid_maps}7f8a12400000-7f8a12401000 r-xp 00000000 00:01 77777 /memfd:evil (deleted)\n"
    );
    assert!(!maps_are_trusted(&memfd, |_, _, _| true));

    // Empty or malformed maps must fail closed.
    assert!(!maps_are_trusted("", |_, _, _| true));
    assert!(!maps_are_trusted("malformed line\n", |_, _, _| true));
    assert!(!maps_are_trusted(
        "7fff123fa000-7fff123fc000 r-xp 00000000 00:00 0 [vdso]\n",
        |_, _, _| true
    ));
}

#[test]
fn real_proc_dev_encoding_mount_ns_and_elf_parser_work() {
    assert!(same_mount_namespace(std::process::id()));

    // Verify Linux makedev(major, minor) encoding for standard and extended devices.
    assert_eq!(parse_dev("00:17"), Some(23));
    assert_eq!(parse_dev("08:01"), Some(0x0801));
    assert_eq!(
        parse_dev("100:203"),
        Some(0x03 | (0x100 << 8) | (0x200 << 12))
    );
    assert_eq!(parse_dev("bad"), None);

    // Verify trusted_mapped_file accepts a real root-owned file with matching
    // dev+ino and rejects it when dev does not match.
    let self_maps = fs::read_to_string("/proc/self/maps").unwrap();
    let mut checked = false;
    for line in self_maps.lines() {
        if let Some((perms, _dev, _inode, path)) = parse_map_line(line)
            && perms.contains('x')
            && path.starts_with('/')
            && !path.starts_with("/nix/store/")
            && !path.ends_with(" (deleted)")
            && let Ok(meta) = fs::symlink_metadata(path)
            && meta.is_file()
            && meta.uid() == 0
            && meta.mode() & 0o022 == 0
            && trusted_ancestors_strict(Path::new(path))
        {
            assert!(trusted_mapped_file(
                Path::new(path),
                meta.dev(),
                meta.ino(),
                &BTreeSet::new()
            ));
            assert!(!trusted_mapped_file(
                Path::new(path),
                meta.dev().wrapping_add(1),
                meta.ino(),
                &BTreeSet::new()
            ));
            checked = true;
            break;
        }
    }
    assert!(
        checked,
        "expected at least one root-owned executable mapping in /proc/self/maps"
    );

    // Verify ELF64 parser reads our own test binary and rejects truncated/non-ELF bytes.
    let self_exe = fs::read_link("/proc/self/exe").unwrap();
    let elf_bytes = read_elf_capped(&self_exe).unwrap();
    let parsed = parse_elf64_dynamic(&elf_bytes, self_exe.parent().unwrap()).unwrap();
    assert!(parsed.interp.is_some());
    assert!(!parsed.needed.is_empty());
    assert!(parse_elf64_dynamic(b"not an elf", Path::new("/")).is_none());
    assert!(parse_elf64_dynamic(b"\x7fELF\x02\x01", Path::new("/")).is_none());
}

#[test]
fn ssh_agent_requires_its_own_systemd_user_service_cgroup() {
    assert!(cgroup_is_ssh_agent(
        "0::/user.slice/user-1000.slice/user@1000.service/app.slice/gcr-ssh-agent.service\n",
        1000
    ));
    assert!(cgroup_is_ssh_agent(
        "0::/user.slice/user-1000.slice/user@1000.service/gcr-ssh-agent.service\n",
        1000
    ));
    // Interactive terminal / app scope must be rejected.
    assert!(!cgroup_is_ssh_agent(
        "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-kitty-123.scope\n",
        1000
    ));
    // Delegated scope spoofing a child gcr-ssh-agent.service must be rejected.
    assert!(!cgroup_is_ssh_agent(
        "0::/user.slice/user-1000.slice/user@1000.service/app.slice/podman.scope/gcr-ssh-agent.service\n",
        1000
    ));
    // Wrong UID cgroup must be rejected.
    assert!(!cgroup_is_ssh_agent(
        "0::/user.slice/user-1001.slice/user@1001.service/app.slice/gcr-ssh-agent.service\n",
        1000
    ));
    // Missing or duplicate unified cgroup entry must fail closed.
    assert!(!cgroup_is_ssh_agent("", 1000));
    assert!(!cgroup_is_ssh_agent(
        "0::/user.slice/user-1000.slice/user@1000.service/app.slice/gcr-ssh-agent.service\n\
         0::/user.slice/user-1000.slice/user@1000.service/app.slice/gcr-ssh-agent.service\n",
        1000
    ));
}
