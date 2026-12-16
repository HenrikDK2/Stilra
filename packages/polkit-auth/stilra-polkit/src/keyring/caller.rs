//! Who may talk to the prompter: the user's own `gnome-keyring-daemon`, which
//! owns `org.freedesktop.secrets`, or `gcr-ssh-agent` (SSH key passphrases), each
//! running a root-owned program file.

use std::{
    collections::VecDeque,
    fs, io,
    os::fd::{AsFd, AsRawFd, BorrowedFd},
    os::unix::fs::MetadataExt,
    path::PathBuf,
};
use stilra_dbus::{Connection, Kind, Message, Value};

const BUS: &str = "org.freedesktop.DBus";
const SECRETS: &str = "org.freedesktop.secrets";
const KEYRING: &str = "gnome-keyring-daemon";
/// Owns no bus name; trusted by its program file alone.
const SSH_AGENT: &str = "gcr-ssh-agent";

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

    let trusted = match trusted_program(credentials.pid) {
        Some(SSH_AGENT) => true,
        Some(KEYRING) => {
            let reply = ask(bus, "GetNameOwner", SECRETS, pending)?;
            reply.kind == Kind::Return
                && matches!(reply.body.first(), Some(Value::String(owner)) if owner == sender)
        }
        _ => false,
    };

    // The executable and bus-owner checks use a numeric PID or name. Ensure
    // the original process did not disappear while those checks ran.
    Ok(trusted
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

fn trusted_ancestors(path: &std::path::Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };

    parent.ancestors().all(|dir| {
        fs::symlink_metadata(dir).is_ok_and(|meta| {
            meta.is_dir()
                && meta.uid() == 0
                && (meta.mode() & 0o022 == 0
                    || dir == std::path::Path::new("/nix/store") && meta.mode() & 0o7777 == 0o1775)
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
    assert!(!trusted_ancestors(std::path::Path::new("gcr-ssh-agent")));
    assert!(trusted_program(std::process::id()).is_none());
}
