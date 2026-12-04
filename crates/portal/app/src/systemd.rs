//! Calls to the systemd user manager. systemd is never bus-activated: a
//! session without it simply answers with an error.
use shared_dbus::{Message, Value};

const SYSTEMD: &str = "org.freedesktop.systemd1";
const MANAGER_PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";

/// Header flag NO_AUTO_START.
const NO_AUTO_START: u8 = 2;

/// Method call on any systemd object.
pub fn call(path: &str, interface: &str, member: &str, body: Vec<Value>) -> Message {
    let mut message = Message::call(SYSTEMD, path, interface, member, body);

    message.flags |= NO_AUTO_START;

    message
}

/// Method call on the manager object.
pub fn manager_call(member: &str, body: Vec<Value>) -> Message {
    call(MANAGER_PATH, MANAGER, member, body)
}
