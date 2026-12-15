//! Passive observations only. The kernel's neighbor cache is not a membership list.
use std::{collections::BTreeSet, net::IpAddr};

use super::{
    Network, Snapshot,
    local::Client,
    rtnl::{DELAY, PROBE, REACHABLE, STALE, Seen},
};

/// An address-resolved, usable unicast hardware address.
fn unicast(mac: [u8; 6]) -> bool {
    mac[0] & 1 == 0 && mac != [0; 6]
}

pub(super) fn attach(client: &mut impl Client, snapshot: &mut Snapshot) {
    let mut pending = snapshot
        .networks
        .iter_mut()
        .filter(|n| n.connected && n.devices.is_none() && n.interface.is_some())
        .peekable();
    if pending.peek().is_none() {
        return;
    }
    let names: Vec<String> = pending
        .by_ref()
        .filter_map(|n| n.interface.clone())
        .collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    // One bounded, unprivileged cache read across all joined networks.
    let Some(entries) = client.neighbors(&refs) else {
        return;
    };
    for network in snapshot
        .networks
        .iter_mut()
        .filter(|n| n.connected && n.devices.is_none() && n.interface.is_some())
    {
        let addresses: BTreeSet<_> = entries
            .iter()
            .filter_map(|seen| usable(network, seen).map(|(ip, _)| ip))
            .collect();
        network.neighbors = Some(addresses.into_iter().map(|ip| ip.to_string()).collect());
    }
}

/// The address and hardware address of a resolved neighbor of this network.
pub(super) fn usable(network: &Network, seen: &Seen) -> Option<(IpAddr, [u8; 6])> {
    let neighbor = &seen.neighbor;
    if Some(seen.dev.as_str()) != network.interface.as_deref()
        || neighbor.state & (REACHABLE | STALE | DELAY | PROBE) == 0
        || !unicast(neighbor.mac)
    {
        return None;
    }
    let ip = neighbor.ip;
    if ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_loopback()
        || network.addresses.contains(&ip.to_string())
    {
        return None;
    }
    match ip {
        IpAddr::V4(v4) if v4.is_broadcast() || v4.is_link_local() || v4.octets()[0] == 0 => None,
        IpAddr::V6(v6) if v6.is_unicast_link_local() || v6.to_ipv4_mapped().is_some() => None,
        _ => Some((ip, neighbor.mac)),
    }
}

#[cfg(test)]
mod tests;
