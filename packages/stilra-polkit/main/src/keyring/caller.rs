//! Who may talk to the prompter: the user's own `gnome-keyring-daemon`, which
//! owns `org.freedesktop.secrets`, or `gcr-ssh-agent` (SSH key passphrases)
//! running inside its systemd user service cgroup — each running an untraced,
//! root-owned program file with only trusted executable memory mappings.

use std::{
    collections::VecDeque,
    fs, io,
    os::fd::{AsFd, AsRawFd, BorrowedFd},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
use stilra_dbus::{Connection, Kind, Message, Value};

const BUS: &str = "org.freedesktop.DBus";
const SECRETS: &str = "org.freedesktop.secrets";
const KEYRING: &str = "gnome-keyring-daemon";
/// Owns no bus name; trusted only when running in its systemd user service cgroup.
const SSH_AGENT: &str = "gcr-ssh-agent";
const SSH_AGENT_UNIT: &str = "gcr-ssh-agent.service";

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

    if !same_user(&credentials) {
        return Ok(false);
    }

    // Headless fixtures play the keyring from a test process.
    if stilra_sys::fixture_var!("STILRA_KEYRING_ANY_CALLER").is_some() {
        return Ok(true);
    }

    let Some(program) = trusted_program(credentials.pid) else {
        return Ok(false);
    };

    if !untraced(credentials.pid) || !trusted_maps(credentials.pid) {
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

/// A known program, as a root-owned file nobody else can write, under root-owned
/// non-writable ancestor directories. Nix wraps programs as `.name-wrapped`, and
/// a replaced executable reads ` (deleted)`.
fn trusted_program(pid: u32) -> Option<&'static str> {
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

    Some(program)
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

/// Reject processes with untrusted executable mappings (e.g. `LD_PRELOAD`,
/// `LD_LIBRARY_PATH` to user-writable libraries, `memfd`, anonymous `PROT_EXEC`,
/// or writable+executable pages).
fn trusted_maps(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/maps"))
        .is_ok_and(|maps| maps_are_trusted(&maps, trusted_mapped_file))
}

fn parse_map_line(line: &str) -> Option<(&str, &str, u64, &str)> {
    let mut parts = line.split_ascii_whitespace();
    let _addr = parts.next()?;
    let perms = parts.next()?;
    let _offset = parts.next()?;
    let dev = parts.next()?;
    let inode_str = parts.next()?;
    let inode: u64 = inode_str.parse().ok()?;
    let rest_offset = (inode_str.as_ptr() as usize)
        .checked_sub(line.as_ptr() as usize)?
        .checked_add(inode_str.len())?;
    let path = line.get(rest_offset..)?.trim_start();
    Some((perms, dev, inode, path))
}

fn maps_are_trusted(maps: &str, mut verify_file: impl FnMut(&Path, u64) -> bool) -> bool {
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
            if dev != "00:00" || inode != 0 {
                return false;
            }
            continue;
        }
        if path.is_empty() || inode == 0 || path.ends_with(" (deleted)") {
            return false;
        }
        let file = Path::new(path);
        if !file.is_absolute() || !verify_file(file, inode) {
            return false;
        }
        saw_file_exec = true;
    }
    saw_file_exec
}

fn trusted_mapped_file(path: &Path, inode: u64) -> bool {
    if !trusted_ancestors(path) {
        return false;
    }
    fs::symlink_metadata(path).is_ok_and(|meta| {
        meta.is_file() && meta.uid() == 0 && meta.mode() & 0o022 == 0 && meta.ino() == inode
    })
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
fn untrusted_or_injected_executable_maps_are_rejected() {
    let valid_maps = "\
55a8f1234000-55a8f1250000 r-xp 00001000 08:01 12345 /nix/store/abc-gcr/bin/.gcr-ssh-agent-wrapped
7f8a12340000-7f8a12360000 r-xp 00000000 08:01 67890 /nix/store/def-glibc/lib/libc.so.6
7f8a12360000-7f8a12370000 rw-p 00000000 08:01 99999 /home/user/.local/share/keyrings/login.keyring
7fff123fa000-7fff123fc000 r-xp 00000000 00:00 0     [vdso]
ffffffffff600000-ffffffffff601000 --xp 00000000 00:00 0 [vsyscall]
";
    let only_nix = |path: &Path, _ino: u64| path.starts_with("/nix/store/");
    assert!(maps_are_trusted(valid_maps, only_nix));

    // LD_PRELOAD from /tmp or user home must be rejected.
    let preloaded =
        format!("{valid_maps}7f8a12400000-7f8a12402000 r-xp 00000000 08:01 55555 /tmp/evil.so\n");
    assert!(!maps_are_trusted(&preloaded, only_nix));

    // Anonymous PROT_EXEC (shellcode) must be rejected.
    let anon_exec = format!("{valid_maps}7f8a12400000-7f8a12401000 r-xp 00000000 00:00 0 \n");
    assert!(!maps_are_trusted(&anon_exec, only_nix));

    // Writable + executable mapping must be rejected.
    let rwx = "\
55a8f1234000-55a8f1250000 rwxp 00001000 08:01 12345 /nix/store/abc-gcr/bin/.gcr-ssh-agent-wrapped
";
    assert!(!maps_are_trusted(rwx, only_nix));

    // memfd / deleted executable mapping must be rejected.
    let memfd = format!(
        "{valid_maps}7f8a12400000-7f8a12401000 r-xp 00000000 00:01 77777 /memfd:evil (deleted)\n"
    );
    assert!(!maps_are_trusted(&memfd, |_, _| true));

    // Empty or malformed maps must fail closed.
    assert!(!maps_are_trusted("", |_, _| true));
    assert!(!maps_are_trusted("malformed line\n", |_, _| true));
    assert!(!maps_are_trusted(
        "7fff123fa000-7fff123fc000 r-xp 00000000 00:00 0 [vdso]\n",
        |_, _| true
    ));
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
