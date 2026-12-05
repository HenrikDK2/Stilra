//! NetworkManager snapshots and commands over a caller-owned system bus.
#![forbid(unsafe_code)]

use std::{collections::HashMap, io};
use stilra_dbus::{
    Connection, Message,
    object_manager::{ObjectMirror, Objects},
};

mod commands;
mod ethernet;
mod events;
mod model;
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
    pending: HashMap<u32, Pending>,
    last_error: Option<String>,
}

impl Network {
    pub fn attach(bus: &mut Connection) -> io::Result<Self> {
        Ok(Self {
            mirror: ObjectMirror::watch(bus, NM, "/org/freedesktop")?,
            profiles: Objects::default(),
            pending: HashMap::new(),
            last_error: None,
        })
    }

    pub fn take_error(&mut self) -> Option<String> {
        self.last_error.take()
    }

    fn owner(&self) -> io::Result<&str> {
        self.mirror.owner().ok_or_else(unavailable)
    }

    fn send(&mut self, bus: &mut Connection, msg: Message, pending: Pending) -> io::Result<()> {
        self.pending.insert(bus.send(msg)?, pending);

        Ok(())
    }
}

fn unavailable() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "service unavailable")
}
