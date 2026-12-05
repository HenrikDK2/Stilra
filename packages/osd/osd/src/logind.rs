//! One-shot calls to systemd-logind on the system bus.

use std::{io, os::fd::AsFd, time::Duration};
use stilra_dbus::{Connection, Kind, Message, Value};
use stilra_sys::event::{Poll, Timer};

const DESTINATION: &str = "org.freedesktop.login1";
const MANAGER_PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";

/// The calling process's own session, whatever its id.
const SESSION_PATH: &str = "/org/freedesktop/login1/session/auto";
const SESSION: &str = "org.freedesktop.login1.Session";

/// Poll tokens of `call`.
const TOKEN_BUS: u64 = 1;
const TOKEN_TIMEOUT: u64 = 2;

/// How long a call may wait for its reply.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

/// A logind transition on the manager object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transition {
    Suspend,
    Reboot,
    PowerOff,
}

impl Transition {
    fn member(self) -> &'static str {
        match self {
            Self::Suspend => "Suspend",
            Self::Reboot => "Reboot",
            Self::PowerOff => "PowerOff",
        }
    }
}

/// Sends `message` on the system bus and waits for its reply.
///
/// Returns the bus error name and text as an error.
pub fn call(message: Message) -> io::Result<()> {
    let mut bus = Connection::system()?;
    let poll = Poll::new()?;
    let timeout = Timer::new()?;
    // A scaled test clock shortens the wait like every other product timeout.
    let scale = u64::from(stilra_os::time::scale());
    timeout.set(REPLY_TIMEOUT.as_nanos() as u64 / scale)?;
    poll.watch(timeout.as_fd(), TOKEN_TIMEOUT)?;

    let serial = bus.send(message)?;

    loop {
        let wants_write = bus.wants_write();
        poll.watch_service(bus.as_fd(), TOKEN_BUS, true, wants_write, false)?;

        if poll.wait()? == TOKEN_TIMEOUT {
            return Err(io::ErrorKind::TimedOut.into());
        }

        bus.flush()?;

        for reply in bus.poll_read()? {
            if reply.reply_serial != Some(serial) {
                continue;
            }

            return match reply.kind {
                Kind::Error => Err(io::Error::other(error_text(&reply))),
                _ => Ok(()),
            };
        }
    }
}

fn error_text(reply: &Message) -> String {
    let name = reply.error_name.as_deref().unwrap_or("error");

    match reply.body.first() {
        Some(Value::String(text)) => format!("{name}: {text}"),
        _ => name.to_owned(),
    }
}

/// Sets backlight `device` to the raw level, without blocking the caller.
pub fn set_brightness(device: &str, raw: u32) {
    let message = Message::call(
        DESTINATION,
        SESSION_PATH,
        SESSION,
        "SetBrightness",
        vec![
            Value::String("backlight".into()),
            Value::String(device.into()),
            Value::U32(raw),
        ],
    );

    std::thread::spawn(|| {
        if let Err(error) = call(message) {
            eprintln!("osd: SetBrightness failed: {error}");
        }
    });
}

/// Suspends, reboots or powers off, allowing interactive authorization.
pub fn power(action: Transition) -> io::Result<()> {
    let message = Message::call(
        DESTINATION,
        MANAGER_PATH,
        MANAGER,
        action.member(),
        vec![Value::Bool(true)],
    );

    call(message)
}

/// Asks the session's lock screen to lock (`Session.Lock`).
pub fn lock_session() -> io::Result<()> {
    call(Message::call(
        DESTINATION,
        SESSION_PATH,
        SESSION,
        "Lock",
        vec![],
    ))
}
