//! NetworkManager client and optional Secret Service registration.
#![forbid(unsafe_code)]

pub use stilra_network_client::{
    AccessPoint, ActiveConnection, ActiveNetworks, Connectivity, Ethernet, Gateway, Identity, Kind,
    Link, LinkEvent, Mac, Neighbor, NeighborTable, Network, Prefix, Snapshot, Ssid, Vpn, VpnState,
    WifiAccess, zerotier,
};

#[cfg(feature = "secret-agent")]
use stilra_network_api::{ACTIVE, NM, PROFILE, ROOT};
#[cfg(feature = "secret-agent")]
pub mod secret_agent;
