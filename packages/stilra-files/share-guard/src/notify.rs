//! The owner's side: show the guard's notices. Allow asks for administrator
//! approval through polkit; Block bans the device. Unanswered devices stay
//! refused. Exits once no notice is waiting for an answer.
use std::{
    collections::BTreeMap,
    fs, io,
    os::fd::AsFd,
    path::{Path, PathBuf},
};
use stilra_dbus::{Connection, Kind, Message, Type, Value};
use stilra_samba_admin::{client, devices::Device};
use stilra_share_guard::notice::{DIRECTORY, Notice};
use stilra_sys::event::Poll;

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

fn call(notice: &Notice) -> Message {
    let actions = if notice.device.is_some() {
        ["allow", "Allow", "block", "Block"]
            .map(|s| Value::String(s.into()))
            .to_vec()
    } else {
        Vec::new()
    };
    let clean = |text: &str| {
        text.chars()
            .filter(|c| !c.is_control())
            .take(256)
            .collect::<String>()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    Message::call(
        NAME,
        PATH,
        NAME,
        "Notify",
        vec![
            Value::String("Files".into()),
            Value::U32(0),
            Value::String("folder-remote".into()),
            Value::String(clean(&notice.title)),
            Value::String(clean(&notice.body)),
            Value::Array(Type::Basic('s'), actions),
            Value::dict_sv([
                ("desktop-entry".into(), Value::String("files".into())),
                (
                    "urgency".into(),
                    Value::Byte(if notice.device.is_some() { 2 } else { 1 }),
                ),
            ]),
            Value::I32(0),
        ],
    )
}

fn pending(directory: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    files
}

fn answer(account: &str, device: Device, key: &str) {
    let _ = match key {
        "allow" => client::allow_device(account, device),
        "block" => client::ban_device(device),
        _ => Ok(()),
    };
}

pub fn run() -> io::Result<()> {
    let uid = stilra_sys::peercred::effective_uid();
    let directory = Path::new(DIRECTORY).join(uid.to_string());
    let mut bus = Connection::session()?;
    for member in ["ActionInvoked", "NotificationClosed"] {
        bus.add_match(&format!(
            "type='signal',sender='{NAME}',interface='{NAME}',member='{member}'"
        ))?;
    }
    // Reply serial → device question; notification id → device question.
    let mut sent: BTreeMap<u32, (String, Device)> = BTreeMap::new();
    let mut open: BTreeMap<u32, (String, Device)> = BTreeMap::new();
    for path in pending(&directory) {
        let notice = fs::read(&path).ok().and_then(|b| Notice::decode(&b));
        let _ = fs::remove_file(&path);
        let Some(notice) = notice else { continue };
        let serial = bus.send(call(&notice))?;
        if let Some(question) = notice.device {
            sent.insert(serial, question);
        }
    }
    let poll = Poll::new()?;
    poll.watch(bus.as_fd(), 1)?;
    while !sent.is_empty() || !open.is_empty() {
        poll.wait()?;
        for message in bus.poll_read()? {
            match (
                message.kind,
                message.member.as_deref(),
                message.body.as_slice(),
            ) {
                (Kind::Return, _, [Value::U32(id), ..]) => {
                    if let Some(question) = message.reply_serial.and_then(|s| sent.remove(&s)) {
                        open.insert(*id, question);
                    }
                }
                (Kind::Error, ..) => {
                    if let Some(serial) = message.reply_serial {
                        sent.remove(&serial);
                    }
                }
                (Kind::Signal, Some("ActionInvoked"), [Value::U32(id), Value::String(key), ..]) => {
                    if let Some((account, device)) = open.remove(id) {
                        answer(&account, device, key);
                    }
                }
                (Kind::Signal, Some("NotificationClosed"), [Value::U32(id), ..]) => {
                    open.remove(id);
                }
                _ => {}
            }
        }
    }
    Ok(())
}
