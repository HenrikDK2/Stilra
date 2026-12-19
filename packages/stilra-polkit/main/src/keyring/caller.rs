//! Who may talk to the prompter: the user's own `gnome-keyring-daemon`, which
//! owns `org.freedesktop.secrets`, or `gcr-ssh-agent` (SSH key passphrases)
//! running inside its systemd user service cgroup — each running an untraced,
//! root-owned program file in the same mount namespace with only trusted
//! executable memory mappings inside its runtime closure.

use std::{
    collections::VecDeque,
    fs, io,
    os::fd::{AsFd, AsRawFd, BorrowedFd},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
use stilra_dbus::{Connection, Kind, Message, Value};

mod elf;
mod maps;

use maps::trusted_maps;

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

#[cfg(test)]
mod tests;
