//! NetworkManager snapshots and commands over a caller-owned system bus.
#![forbid(unsafe_code)]

use std::io;
use stilra_dbus::{
    Connection, ReplyTracker,
    object_manager::{MirrorBuilder, ObjectMirror, Objects},
};

mod commands;
mod ethernet;
mod events;
mod model;
#[cfg(feature = "secret-agent")]
pub mod secret_agent;
mod watch;
pub use ethernet::Ethernet;
pub use model::{AccessPoint, Snapshot, Vpn, VpnState};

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
/// ```text
/// let mut bus = stilra_dbus::Connection::system()?;
/// let network = stilra_network::Network::attach(&mut bus)?;
/// assert!(network.current().is_none());
/// ```
pub struct Network {
    mirror: ObjectMirror,
    profiles: Objects,
    pending: ReplyTracker<Pending>,
    last_error: Option<String>,
    watched: watch::Watched,
}

/// Interfaces whose property changes the snapshot reads. `AccessPoint` is followed by
/// [`Network::watch_access_points`] and the connected point instead.
const WATCHED: [&str; 6] = [
    NM,
    WIFI,
    WIRED,
    ACTIVE,
    "org.freedesktop.NetworkManager.Device",
    "org.freedesktop.NetworkManager.IP4Config",
];

impl Network {
    pub fn attach(bus: &mut Connection) -> io::Result<Self> {
        let mirror = MirrorBuilder::new(NM)
            .root("/org/freedesktop")
            .properties_anywhere(&WATCHED)
            .start(bus)?;
        // A saved profile changed: its settings are read again.
        bus.add_match(&format!(
            "type='signal',sender='{NM}',interface='{PROFILE}',member='Updated'"
        ))?;

        Ok(Self {
            mirror,
            profiles: Objects::default(),
            pending: ReplyTracker::default(),
            last_error: None,
            watched: watch::Watched::default(),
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
