//! The owner's side: show the guard's notices. Allow asks for administrator
//! approval through polkit; Block bans the device. Unanswered devices stay
//! refused. Exits once no notice is waiting for an answer.
use std::{
    collections::BTreeMap,
    fs, io,
    os::fd::AsFd,
    path::{Path, PathBuf},
};
use stilra_dbus::{Connection, Kind, Message, NameWatch, Type, Value};
use stilra_samba_admin::{client, devices::Device};
use stilra_share_guard::notice::{DIRECTORY, Notice};
use stilra_sys::{event::Poll, inotify::DirectoryWatch};

use crate::tools;

const BUS: &str = "org.freedesktop.DBus";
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
    };
    // Only the body is markup; a title is shown as it is.
    let body = clean(&notice.body)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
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
            Value::String(body),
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

/// The account and the device a notice asks about.
type Question = (String, Device);

/// Questions waiting for the notification daemon or for the owner.
#[derive(Default)]
struct Questions {
    /// By the serial of the request that shows them.
    sent: BTreeMap<u32, Question>,
    /// By the notification id of the daemon that shows them.
    open: BTreeMap<u32, Question>,
}

impl Questions {
    fn is_empty(&self) -> bool {
        self.sent.is_empty() && self.open.is_empty()
    }

    /// Follows `message`; returns the question it answers and the answer. Any program can
    /// send a reply or a signal straight to us, past the match rules: only `daemon`, the
    /// owner of the notification name, may show, answer or close a question.
    fn follow<'a>(
        &mut self,
        message: &'a Message,
        daemon: Option<&str>,
    ) -> Option<(Question, &'a str)> {
        let sender = message.sender.as_deref()?;

        // The bus itself reports a daemon that is missing or gone.
        if Some(sender) != daemon && !(message.kind == Kind::Error && sender == BUS) {
            return None;
        }

        match (
            message.kind,
            message.member.as_deref(),
            message.body.as_slice(),
        ) {
            (Kind::Return, _, [Value::U32(id), ..]) => {
                let question = self.sent.remove(&message.reply_serial?)?;
                self.open.insert(*id, question);
                None
            }
            (Kind::Error, ..) => {
                self.sent.remove(&message.reply_serial?);
                None
            }
            (Kind::Signal, Some("ActionInvoked"), [Value::U32(id), Value::String(key), ..]) => {
                let question = self.open.remove(id)?;
                Some((question, key))
            }
            (Kind::Signal, Some("NotificationClosed"), [Value::U32(id), ..]) => {
                self.open.remove(id);
                None
            }
            _ => None,
        }
    }
}

fn answer(account: &str, device: Device, key: &str) {
    let result = match key {
        "allow" => client::allow_device(account, device),
        "block" => client::ban_device(device),
        _ => Ok(()),
    };
    if let Err(error) = result {
        stilra_log::warn!(
            "notify",
            action = key,
            error = error,
            "device action failed"
        );
    }
}

/// Shows and removes every waiting notice; questions go to `sent` by reply serial.
fn show(
    bus: &mut Connection,
    directory: &Path,
    sent: &mut BTreeMap<u32, Question>,
) -> io::Result<()> {
    for path in pending(directory) {
        let notice = fs::read(&path).ok().and_then(|b| Notice::decode(&b));
        if let Err(error) = fs::remove_file(&path)
            && error.kind() != io::ErrorKind::NotFound
        {
            stilra_log::warn!("notify", error = error, "could not remove notice file");
        }
        let Some(notice) = notice else { continue };
        let serial = bus.send(call(&notice))?;
        if let Some(question) = notice.device {
            sent.insert(serial, question);
        }
    }

    Ok(())
}

pub fn run() -> io::Result<()> {
    let uid = stilra_sys::peercred::effective_uid();
    serve(
        Connection::session()?,
        &Path::new(DIRECTORY).join(uid.to_string()),
    )
}

/// Shows the notices in `directory` until none waits for an answer.
fn serve(mut bus: Connection, directory: &Path) -> io::Result<()> {
    for member in ["ActionInvoked", "NotificationClosed"] {
        bus.add_match(&format!(
            "type='signal',sender='{NAME}',interface='{NAME}',member='{member}'"
        ))?;
    }
    let mut daemon = NameWatch::name(&mut bus, NAME)?;
    let mut questions = Questions::default();
    let poll = Poll::new()?;
    poll.watch(bus.as_fd(), 1)?;
    // The path unit starts nothing while this runs, and a question can stay open for
    // hours: later notices are seen here. Watched before the first look, so none is missed.
    let mut watch = match DirectoryWatch::new(&[directory.to_path_buf()]) {
        Ok(watch) => {
            poll.watch(watch.as_fd(), 2)?;
            Some(watch)
        }
        Err(error) => {
            let text = format!("later notices wait for this one: {error}");
            tools::journal("stilra-share-notify", &text, &[]);
            None
        }
    };
    loop {
        // The last look comes after the last answer: a notice can arrive between the two.
        if questions.is_empty() {
            show(&mut bus, directory, &mut questions.sent)?;

            if questions.is_empty() {
                return Ok(());
            }
        }

        poll.wait()?;
        if let Some(watch) = &mut watch
            && watch.changed()?
        {
            show(&mut bus, directory, &mut questions.sent)?;
        }
        for message in bus.poll_read()? {
            if daemon.handle(&mut bus, &message)?.is_some() {
                // What the previous daemon showed went with it; its devices stay refused.
                questions.open.clear();
            }
            if let Some(((account, device), key)) = questions.follow(&message, daemon.owner(NAME)) {
                answer(&account, device, key);
            }
        }
    }
}

#[cfg(test)]
mod tests;
