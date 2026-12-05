//! Aggregate battery state from UPower on a caller-owned system bus.
#![forbid(unsafe_code)]

use std::io;
use stilra_dbus::{
    Connection, Kind, Message, ReplyTracker,
    object_manager::{MirrorBuilder, ObjectChange, ObjectMirror},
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
    pending: ReplyTracker<(String, String)>,
    battery: Option<Battery>,
    last_error: Option<String>,
}

impl BatteryMonitor {
    pub fn attach(bus: &mut Connection) -> io::Result<Self> {
        Ok(Self {
            mirror: MirrorBuilder::new(SERVICE).properties_only().start(bus)?,
            pending: ReplyTracker::default(),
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
        let msg = stilra_dbus::Proxy::new(&path, &interface).get_all(owner);

        self.pending.call(bus, msg, (path, interface))
    }

    fn reply(&mut self, msg: &mut Message) -> bool {
        let sender = msg.sender.as_deref();
        let trusted = self
            .mirror
            .owner()
            .is_some_and(|owner| sender == Some(owner))
            || msg.kind == Kind::Error && sender == Some(BROKER);
        if !trusted {
            return false;
        }

        let Some((path, interface)) = self.pending.take_awaiting(msg) else {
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

impl stilra_dbus::Service for BatteryMonitor {
    type Event = bool;

    fn connect(bus: &mut Connection) -> io::Result<Self> {
        Self::attach(bus)
    }

    fn on_message(
        &mut self,
        bus: &mut Connection,
        message: &mut Message,
    ) -> io::Result<Self::Event> {
        self.dispatch(bus, message)
    }
}
