//! Who may talk to the prompter: the user's own `gnome-keyring-daemon`, which
//! owns `org.freedesktop.secrets`, or `gcr-ssh-agent` (SSH key passphrases), each
//! running a root-owned program file.

use std::{collections::VecDeque, fs, os::fd::AsRawFd, os::unix::fs::MetadataExt, path::PathBuf};
use stilra_dbus::{Connection, Message, Value};

const BUS: &str = "org.freedesktop.DBus";
const SECRETS: &str = "org.freedesktop.secrets";
const KEYRING: &str = "gnome-keyring-daemon";
/// Owns no bus name; trusted by its program file alone.
const SSH_AGENT: &str = "gcr-ssh-agent";

struct Credentials {
    uid: u32,
    pid: u32,
}

/// Look up `member` on the bus daemon, keeping unrelated messages for later dispatch.
fn ask(
    bus: &mut Connection,
    member: &str,
    name: &str,
    pending: &mut VecDeque<Message>,
) -> Option<Message> {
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
    .ok()
}

fn credentials(
    bus: &mut Connection,
    sender: &str,
    pending: &mut VecDeque<Message>,
) -> Option<Credentials> {
    let reply = ask(bus, "GetConnectionCredentials", sender, pending)?;
    let dictionary = reply.body.first()?.as_dict_sv().ok()?;
    let number = |key| match dictionary.get(key) {
        Some(Value::U32(value)) => Some(*value),
        _ => None,
    };

    // A pidfd names the process even if its pid is reused; prefer it when the bus gives one.
    let from_fd = match dictionary.get("ProcessFD") {
        Some(Value::Fd(index)) => reply
            .fds
            .get(*index as usize)
            .and_then(|fd| fdinfo_pid(fd.as_raw_fd())),
        _ => None,
    };

    Some(Credentials {
        uid: number("UnixUserID")?,
        pid: from_fd.or_else(|| number("ProcessID"))?,
    })
}

fn fdinfo_pid(fd: i32) -> Option<u32> {
    fs::read_to_string(format!("/proc/self/fdinfo/{fd}"))
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("Pid:"))
        .and_then(|pid| pid.trim().parse().ok())
}

/// May `sender` begin a prompt? Checked on every `BeginPrompting`, never cached.
pub fn allowed(bus: &mut Connection, sender: &str, pending: &mut VecDeque<Message>) -> bool {
    let Some(credentials) = credentials(bus, sender, pending) else {
        return false;
    };

    if !same_user(&credentials) {
        return false;
    }

    // Headless fixtures play the keyring from a test process.
    if stilra_sys::fixture_var!("STILRA_KEYRING_ANY_CALLER").is_some() {
        return true;
    }

    match trusted_program(credentials.pid) {
        Some(SSH_AGENT) => true,
        Some(KEYRING) => {
            let owner = ask(bus, "GetNameOwner", SECRETS, pending).and_then(|reply| {
                match reply.body.first() {
                    Some(Value::String(owner)) => Some(owner.clone()),
                    _ => None,
                }
            });

            owner.as_deref() == Some(sender)
        }
        _ => false,
    }
}

/// The bus reports the peer's uid; it must match this process and the peer's own `/proc` owner.
fn same_user(credentials: &Credentials) -> bool {
    let own = fs::metadata("/proc/self").map(|meta| meta.uid());
    let peer = fs::metadata(format!("/proc/{}", credentials.pid)).map(|meta| meta.uid());

    own.is_ok_and(|own| own == credentials.uid && peer.is_ok_and(|peer| peer == own))
}

/// A known program, as a root-owned file nobody else can write. Nix wraps programs as
/// `.name-wrapped`, and a replaced executable reads ` (deleted)`.
fn trusted_program(pid: u32) -> Option<&'static str> {
    let link = fs::read_link(format!("/proc/{pid}/exe")).ok()?;

    let text = link.to_string_lossy();
    let path = PathBuf::from(text.strip_suffix(" (deleted)").unwrap_or(&text));
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = name.trim_start_matches('.').trim_end_matches("-wrapped");

    let program = [KEYRING, SSH_AGENT]
        .into_iter()
        .find(|program| *program == name)?;

    root_owned(&path).then_some(program)
}

fn root_owned(path: &std::path::Path) -> bool {
    let file = fs::metadata(path);
    let directory = path.parent().map(fs::metadata);

    file.is_ok_and(|meta| meta.uid() == 0 && meta.mode() & 0o022 == 0)
        && directory.is_some_and(|meta| meta.is_ok_and(|meta| meta.uid() == 0))
}
