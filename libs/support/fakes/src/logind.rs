//! A login service for a guest without one: one local session whose devices are the real
//! nodes, opened as the user the fake runs as.
//!
//! It answers what `stilra_login::Seat` asks, so a compositor can drive a real DRM device
//! in a virtual machine that boots in seconds. `Seat.SwitchTo` pauses the devices for any
//! console but the first and gives them back for that one; the card's descriptor stays its
//! master throughout. Consoles after the second do not wait for the session to let go.

use crate::{
    bus::Peer,
    polkit::LOGIN,
    value::{path, string},
};
use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    io::Result,
    os::{fd::OwnedFd, unix::fs::OpenOptionsExt},
    sync::Arc,
};
use stilra_dbus::{Kind, Message, Value};

const SESSION: &str = "/org/freedesktop/login1/session/c1";
const INTERFACE: &str = "org.freedesktop.login1.Session";
const SEAT: &str = "/org/freedesktop/login1/seat/seat0";
const O_NONBLOCK: i32 = 0o4000;

/// Major and minor number.
type Device = (u32, u32);

/// Serves the bus at `address` until it closes; calls `ready` once the name is owned.
pub fn serve(address: &str, ready: impl FnOnce()) -> Result<()> {
    let mut peer = Peer::connect(address)?;
    peer.claim(LOGIN)?;
    ready();
    let mut taken = HashMap::new();

    loop {
        while let Some(message) = peer.take_pending() {
            if message.kind == Kind::Call {
                let answer = answer(&message, &mut taken);
                peer.send(answer)?;

                if let (Some("SwitchTo"), [Value::U32(console)]) =
                    (message.member.as_deref(), message.body.as_slice())
                {
                    for (device, descriptor) in &taken {
                        peer.send(switched(*device, descriptor, *console))?;
                    }
                }
            }
        }

        peer.wait(None, None)?;
    }
}

fn answer(call: &Message, taken: &mut HashMap<Device, Arc<OwnedFd>>) -> Message {
    match (call.member.as_deref(), call.body.as_slice()) {
        (Some("GetSessionByPID"), _) => call.reply(vec![path(SESSION)]),
        (Some("Get"), [_, Value::String(name)]) if name == "Seat" => {
            let seat = Value::Struct(vec![string("seat0"), path(SEAT)]);
            call.reply(vec![Value::Variant(Box::new(seat))])
        }
        (Some("TakeDevice"), [Value::U32(major), Value::U32(minor)]) => {
            match open((*major, *minor)) {
                Ok(file) => {
                    let descriptor = Arc::new(OwnedFd::from(file));
                    taken.insert((*major, *minor), descriptor.clone());
                    let mut reply = call.reply(vec![Value::Fd(0), Value::Bool(false)]);
                    reply.fds.push(descriptor);
                    reply
                }
                Err(error) => call.error("System.Error.ENODEV", &error.to_string()),
            }
        }
        (Some("ReleaseDevice"), [Value::U32(major), Value::U32(minor)]) => {
            taken.remove(&(*major, *minor));
            call.reply(Vec::new())
        }
        (Some("TakeControl" | "ReleaseControl" | "PauseDeviceComplete" | "SwitchTo"), _) => {
            call.reply(Vec::new())
        }
        (member, _) => call.error(
            "org.freedesktop.DBus.Error.UnknownMethod",
            member.unwrap_or_default(),
        ),
    }
}

/// What the session hears about `device` when its console comes to the front or leaves it.
fn switched((major, minor): Device, descriptor: &Arc<OwnedFd>, console: u32) -> Message {
    let device = [Value::U32(major), Value::U32(minor)];
    let front = console == 1;
    let (member, last) = match console {
        1 => ("ResumeDevice", Value::Fd(0)),
        2 => ("PauseDevice", string("pause")),
        _ => ("PauseDevice", string("force")),
    };
    let body = device.into_iter().chain([last]).collect();
    let mut signal = Message::signal(SESSION, INTERFACE, member, body);

    if front {
        signal.fds.push(descriptor.clone());
    }

    signal
}

/// Opens the node that sysfs names for `device`.
fn open((major, minor): Device) -> Result<File> {
    let events = std::fs::read_to_string(format!("/sys/dev/char/{major}:{minor}/uevent"))?;
    let name = events
        .lines()
        .find_map(|line| line.strip_prefix("DEVNAME="))
        .ok_or_else(|| crate::bus::failed("the device has no node"))?;

    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(O_NONBLOCK)
        .open(format!("/dev/{name}"))
}
