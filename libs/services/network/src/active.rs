//! Which networks the machine is on: one entry per active NetworkManager connection.

mod read;
#[cfg(test)]
mod tests;

use crate::{
    ACTIVE, DEVICE, DHCP4, IP4, IP6, Identity, Mac, NeighborTable, Network, Prefix, ROOT, Ssid,
};
use std::net::IpAddr;
use stilra_dbus::object_manager::ObjectChange;

/// Broad connection type. Everything but Wi-Fi and Ethernet is [`Kind::Other`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Wifi,
    Ethernet,
    Other,
}

/// The access point a Wi-Fi connection is joined to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiAccess {
    pub ssid: Ssid,
    /// True when the access point advertises no encryption at all.
    pub open: bool,
}

/// A default gateway and, when the kernel resolved it, its hardware address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gateway {
    pub ip: IpAddr,
    pub mac: Option<Mac>,
}

/// One active (or activating) NetworkManager connection.
///
/// ```
/// fn trusted(connection: &stilra_network::ActiveConnection) -> bool {
///     connection.activated && connection.identity().is_some()
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveConnection {
    /// NetworkManager object path of the active connection.
    pub path: String,
    /// UUID of the saved connection profile.
    pub uuid: String,
    /// The profile's name, such as `Home` or `Wired connection 1`.
    pub name: String,
    pub kind: Kind,
    /// NetworkManager's type name, such as `802-11-wireless`, `vpn` or `tun`.
    pub type_name: String,
    /// VPN and tunnel connections, whose gateway is not on the local link.
    pub tunnel: bool,
    /// False while the connection is still activating: its details are not final.
    pub activated: bool,
    /// Carries the default route for IPv4 or IPv6.
    pub default_route: bool,
    /// The interface that carries the IP configuration. Unknown for VPN plugins, whose
    /// tunnel device NetworkManager does not report.
    pub interface: Option<String>,
    /// None for other kinds, or while the access point is not known.
    pub wifi: Option<WifiAccess>,
    /// On-link prefixes of both families, IPv4 first. Includes link-local prefixes.
    pub prefixes: Vec<Prefix>,
    /// This computer's own addresses on the connection, IPv4 first.
    pub addresses: Vec<IpAddr>,
    /// IPv4 gateway first, then IPv6. Empty for tunnels, which have no link-layer gateway.
    pub gateways: Vec<Gateway>,
    /// The DHCPv4 server identifier of the current lease.
    pub dhcp_server: Option<IpAddr>,
    /// The first LLDP neighbour as `chassis-id/port-id`, when LLDP is enabled on the link.
    pub lldp: Option<String>,
}

impl ActiveConnection {
    /// The gateway used to identify the network: the IPv4 one when configured.
    pub fn gateway(&self) -> Option<&Gateway> {
        self.gateways.first()
    }

    pub fn gateway_mac(&self) -> Option<Mac> {
        self.gateway()?.mac
    }

    /// The network identity, when this is a Wi-Fi or Ethernet connection and everything it
    /// is made of is known. None means "cannot say which network": treat it as untrusted.
    pub fn identity(&self) -> Option<Identity> {
        let uuid = self.uuid.clone();

        match self.kind {
            Kind::Wifi => Some(Identity::Wifi {
                uuid,
                ssid: self.wifi.as_ref()?.ssid.clone(),
            }),
            Kind::Ethernet => Some(Identity::Ethernet {
                uuid,
                gateway_mac: self.gateway_mac()?,
            }),
            Kind::Other => None,
        }
    }
}

/// The machine's active connections, or the fact that they cannot be told.
///
/// `Unknown` means NetworkManager is absent, restarting or has not answered yet. It is not
/// an empty list: callers must fail closed.
///
/// ```
/// fn offline(networks: &stilra_network::ActiveNetworks) -> bool {
///     networks.known().is_some_and(|connections| connections.is_empty())
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActiveNetworks {
    Unknown,
    Known(Vec<ActiveConnection>),
}

impl ActiveNetworks {
    pub fn known(&self) -> Option<&[ActiveConnection]> {
        match self {
            Self::Known(connections) => Some(connections),
            Self::Unknown => None,
        }
    }
}

impl Network {
    /// Active connections, reading gateway addresses from the kernel's neighbour table.
    /// An unreadable table leaves the gateway addresses unresolved.
    pub fn active_networks(&self) -> ActiveNetworks {
        let first = self.active_networks_with(&NeighborTable::read().unwrap_or_default());
        // An idle gateway's entry goes stale: nudge it and look again.
        let wanted: Vec<(String, IpAddr)> = first
            .known()
            .unwrap_or_default()
            .iter()
            .filter(|c| !c.tunnel)
            .flat_map(|c| {
                let interface = c.interface.clone()?;
                Some(
                    c.gateways
                        .iter()
                        .filter(|g| g.mac.is_none())
                        .map(move |g| (interface.clone(), g.ip)),
                )
            })
            .flatten()
            .collect();
        if wanted.is_empty() {
            return first;
        }
        match NeighborTable::read_confirming(&wanted) {
            Ok(table) => self.active_networks_with(&table),
            Err(_) => first,
        }
    }

    pub fn active_networks_with(&self, neighbors: &NeighborTable) -> ActiveNetworks {
        if self.mirror.owner().is_none() {
            return ActiveNetworks::Unknown;
        }

        read::networks(self.mirror.objects(), neighbors)
    }

    /// True when the most recent [`Network::dispatch`] changed an active connection, a device
    /// or an IP configuration, or NetworkManager appeared, vanished or finished loading.
    /// Read [`Network::active_networks`] again when it is set. Neighbour table changes, such
    /// as a new gateway on an unchanged link, send no signal.
    pub fn identity_changed(&self) -> bool {
        self.identity_changed
    }
}

/// Object kinds an identity is read from, by NetworkManager path segment.
const OBJECTS: [&str; 5] = [
    "ActiveConnection",
    "Devices",
    "IP4Config",
    "IP6Config",
    "DHCP4Config",
];

pub(super) fn identity_interface(interface: &str) -> bool {
    matches!(interface, ACTIVE | DEVICE | IP4 | IP6 | DHCP4)
}

pub(super) fn identity_change(change: &ObjectChange<'_>) -> bool {
    match change {
        ObjectChange::Added(path) | ObjectChange::Removed(path) => path
            .strip_prefix(ROOT)
            .and_then(|rest| rest.strip_prefix('/'))
            .and_then(|rest| rest.split('/').next())
            .is_some_and(|kind| OBJECTS.contains(&kind)),
        ObjectChange::Properties { interface, .. } => identity_interface(interface),
    }
}
