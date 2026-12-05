//! Aggregate battery state from UPower on a caller-owned system bus.
#![forbid(unsafe_code)]

use std::{collections::HashMap, io};
use stilra_dbus::{
    Connection, Kind, Message, Value,
    object_manager::{MirrorBuilder, ObjectChange, ObjectMirror, PROPS},
};

mod model;
pub use model::Battery;

const SERVICE: &str = "org.freedesktop.UPower";
const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const DEVICE: &str = "org.freedesktop.UPower.Device";
const BROKER: &str = "org.freedesktop.DBus";

/// Tracks UPower's aggregate battery. Dispatch messages in receive order.
///
/// ```no_run
/// # fn main() -> std::io::Result<()> {
/// let mut bus = stilra_dbus::Connection::system()?;
/// let mut battery = stilra_upower::BatteryMonitor::attach(&mut bus)?;
/// for mut message in bus.poll_read()? {
///     if battery.dispatch(&mut bus, &mut message)? {
///         println!("{:?}", battery.current());
///     }
/// }
/// # Ok(())
/// # }
/// ```
pub struct BatteryMonitor {
    mirror: ObjectMirror,
    pending: HashMap<u32, (String, String)>,
    battery: Option<Battery>,
    last_error: Option<String>,
}

impl BatteryMonitor {
    pub fn attach(bus: &mut Connection) -> io::Result<Self> {
        Ok(Self {
            mirror: MirrorBuilder::new(SERVICE).properties_only().start(bus)?,
            pending: HashMap::new(),
            battery: None,
            last_error: None,
        })
    }

    pub fn current(&self) -> Option<Battery> {
        self.battery
    }

    pub fn take_error(&mut self) -> Option<String> {
        self.last_error.take()
    }

    /// Apply one message and report whether observers should refresh.
    pub fn dispatch(&mut self, bus: &mut Connection, msg: &mut Message) -> io::Result<bool> {
        let generation = self.mirror.generation();
        let mut followups = Vec::new();
        let handled = self.mirror.dispatch(bus, msg, |change, _| {
            if let ObjectChange::Properties {
                path,
                interface,
                invalidated: true,
            } = change
            {
                followups.push((path.to_owned(), interface.to_owned()));
            }
        })?;

        if self.mirror.generation() != generation {
            self.pending.clear();
            self.battery = None;

            if self.mirror.owner().is_some() {
                self.request(bus, DISPLAY.into(), DEVICE.into())?;
            }

            return Ok(handled);
        }

        if handled {
            for (path, interface) in followups {
                self.request(bus, path, interface)?;
            }

            if msg.kind == Kind::Error {
                self.last_error = msg.error_name.take();
            }
        } else if !self.reply(msg) {
            return Ok(false);
        }

        self.battery = self
            .mirror
            .properties(DISPLAY, DEVICE)
            .and_then(model::decode);

        Ok(true)
    }

    fn request(&mut self, bus: &mut Connection, path: String, interface: String) -> io::Result<()> {
        let owner = self
            .mirror
            .owner()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "service unavailable"))?;
        let msg = Message::call(
            owner,
            &path,
            PROPS,
            "GetAll",
            vec![Value::String(interface.clone())],
        );
        self.pending.insert(bus.send(msg)?, (path, interface));

        Ok(())
    }

    fn reply(&mut self, msg: &mut Message) -> bool {
        if !matches!(msg.kind, Kind::Return | Kind::Error) {
            return false;
        }

        let Some(serial) = msg.reply_serial else {
            return false;
        };

        let sender = msg.sender.as_deref();
        let trusted = self
            .mirror
            .owner()
            .is_some_and(|owner| sender == Some(owner))
            || msg.kind == Kind::Error && sender == Some(BROKER);
        if !trusted {
            return false;
        }

        let Some((path, interface)) = self.pending.remove(&serial) else {
            return false;
        };

        if msg.kind == Kind::Error {
            self.last_error = msg.error_name.take();
        } else if let Some(value) = msg.body.pop() {
            self.mirror.replace_properties(path, interface, value);
        }

        true
    }
}
