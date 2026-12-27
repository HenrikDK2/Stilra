//! Network snapshot values independent of the system bus.
use crate::{Identity, Mac, Prefix, Ssid};
use std::net::IpAddr;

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
/// fn trusted(connection: &stilra_network_api::ActiveConnection) -> bool {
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
/// fn offline(networks: &stilra_network_api::ActiveNetworks) -> bool {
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
