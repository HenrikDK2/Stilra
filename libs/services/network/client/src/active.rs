//! Which networks the machine is on: one entry per active NetworkManager connection.

mod read;
#[cfg(test)]
mod tests;

use crate::{ACTIVE, DEVICE, DHCP4, IP4, IP6, NeighborTable, Network, ROOT};
use std::net::IpAddr;
use stilra_dbus::object_manager::ObjectChange;

use stilra_network_api::{ActiveConnection, ActiveNetworks, Gateway, Kind, WifiAccess};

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
        if !wanted.is_empty() {
            NeighborTable::nudge_missing(&wanted);
        }
        first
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
