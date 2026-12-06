//! NetworkManager snapshots and commands over a caller-owned system bus.
#![forbid(unsafe_code)]

use std::io;
use stilra_dbus::{
    Connection, ReplyTracker,
    object_manager::{ObjectMirror, Objects},
};

mod commands;
mod ethernet;
mod events;
mod model;
#[cfg(feature = "secret-agent")]
pub mod secret_agent;
pub use ethernet::Ethernet;
pub use model::{AccessPoint, Snapshot, Vpn};

const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
/// Access point `Flags` bit set when the point requires privacy.
const AP_FLAG_PRIVACY: u32 = 1;
const WIFI: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const WIRED: &str = "org.freedesktop.NetworkManager.Device.Wired";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const PROFILE: &str = "org.freedesktop.NetworkManager.Settings.Connection";

enum Pending {
    Properties(String, String),
    Profile(String),
    Command,
}

/// NetworkManager client. Dispatch messages in receive order on the attached bus.
///
/// ```no_run
/// # fn main() -> std::io::Result<()> {
/// let mut bus = stilra_dbus::Connection::system()?;
/// let network = stilra_network::Network::attach(&mut bus)?;
/// assert!(network.current().is_none());
/// # Ok(())
/// # }
/// ```
pub struct Network {
    mirror: ObjectMirror,
    profiles: Objects,
    pending: ReplyTracker<Pending>,
    last_error: Option<String>,
}

impl Network {
    pub fn attach(bus: &mut Connection) -> io::Result<Self> {
        Ok(Self {
            mirror: ObjectMirror::watch(bus, NM, "/org/freedesktop")?,
            profiles: Objects::default(),
            pending: ReplyTracker::default(),
            last_error: None,
        })
    }

    pub fn take_error(&mut self) -> Option<String> {
        self.last_error.take()
    }

    fn owner(&self) -> io::Result<&str> {
        self.mirror.owner().ok_or_else(unavailable)
    }
}

fn unavailable() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "service unavailable")
}

impl stilra_dbus::Service for Network {
    type Event = bool;

    fn attach_bus(bus: &mut Connection) -> io::Result<Self> {
        Self::attach(bus)
    }

    fn on_message(
        &mut self,
        bus: &mut Connection,
        message: &mut stilra_dbus::Message,
    ) -> io::Result<Self::Event> {
        self.dispatch(bus, message)
    }
}
