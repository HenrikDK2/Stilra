//! NetworkManager snapshots and commands over a caller-owned system bus.
#![forbid(unsafe_code)]

use std::io;
use stilra_dbus::{
    Connection, ReplyTracker,
    object_manager::{MirrorBuilder, ObjectMirror, Objects},
    unavailable,
};

use stilra_network_api::{ACTIVE, NM, PROFILE, ROOT};
pub use stilra_network_api::{
    ActiveConnection, ActiveNetworks, Connectivity, Gateway, Identity, Kind, Link, LinkEvent, Mac,
    Prefix, Ssid, WifiAccess, zerotier,
};

mod active;
mod commands;
mod ethernet;
mod events;
mod links;
mod model;
mod neighbors;
pub use neighbors::{Neighbor, NeighborTable};
mod watch;
pub use ethernet::Ethernet;
pub use model::{AccessPoint, Snapshot, Vpn, VpnState};

/// Access point `Flags` bit set when the point requires privacy.
const AP_FLAG_PRIVACY: u32 = 1;
const WIFI: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRED: &str = "org.freedesktop.NetworkManager.Device.Wired";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const IP4: &str = "org.freedesktop.NetworkManager.IP4Config";
const IP6: &str = "org.freedesktop.NetworkManager.IP6Config";
const DHCP4: &str = "org.freedesktop.NetworkManager.DHCP4Config";

enum Pending {
    Properties(String, String),
    Profile(String),
    Command,
    Activate(Link),
    Disconnect(Link, String),
}

/// NetworkManager client. Dispatch messages in receive order on the attached bus.
///
/// ```text
/// let mut bus = stilra_dbus::Connection::system()?;
/// let network = stilra_network_client::Network::attach(&mut bus)?;
/// assert!(network.current().is_none());
/// ```
pub struct Network {
    mirror: ObjectMirror,
    profiles: Objects,
    pending: ReplyTracker<Pending>,
    last_error: Option<String>,
    watched: watch::Watched,
    links: Vec<LinkEvent>,
    identity_changed: bool,
}

/// Interfaces whose property changes the snapshot reads. `AccessPoint` is followed by
/// [`Network::watch_access_points`] and the connected point instead.
const WATCHED: [&str; 8] = [NM, WIFI, WIRED, ACTIVE, DEVICE, IP4, IP6, DHCP4];

impl Network {
    pub fn attach(bus: &mut Connection) -> io::Result<Self> {
        let mirror = MirrorBuilder::new(NM)
            .root("/org/freedesktop")
            .properties_anywhere(&WATCHED)
            .start(bus)?;
        links::subscribe(bus)?;
        // A saved profile changed: its settings are read again.
        stilra_dbus::Proxy::new("", PROFILE).watch_signal(bus, "Updated", Some(NM))?;

        Ok(Self {
            mirror,
            profiles: Objects::default(),
            pending: ReplyTracker::default(),
            last_error: None,
            watched: watch::Watched::default(),
            links: Vec::new(),
            identity_changed: false,
        })
    }

    pub fn take_error(&mut self) -> Option<String> {
        self.last_error.take()
    }

    fn owner(&self) -> io::Result<&str> {
        self.mirror.owner().ok_or_else(unavailable)
    }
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
