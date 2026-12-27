//! One refresh of a network's member list: who is on it, whether each device
//! answers, how far away it is and what to call it. Reads only what an
//! unprivileged user may read, and spawns nothing.
//!
//! Members come from the neighbor cache (a MAC that decodes to a node ID on
//! this network) or, when an administrator directory exists, from it. Roots,
//! controllers and bridged non-ZeroTier hosts never appear in either.
use std::{
    collections::{BTreeMap, HashMap},
    net::IpAddr,
};

use super::{
    Device, Network, Peer, Peers, Presence,
    cache::Cache,
    clock::Moment,
    local::Client,
    mac,
    metrics::{Metrics, Peer as Counters},
    names::{self, Source},
    neighbors,
    nicknames::Nicknames,
};

/// Unnamed devices asked per refresh, so a big network spreads the work out.
const LOOKUPS_PER_TICK: usize = 4;

#[derive(Default)]
pub(super) struct Live {
    /// Whether this refresh may contact other members: the SMB connect and the
    /// name queries. Off until the approved member-list UI enables it; passive
    /// reads (metrics file, neighbor table) never depend on it.
    pub probing: bool,
    cache: Cache,
    previous: Option<Metrics>,
    latency: HashMap<u64, u32>,
}

fn hex(id: &str) -> Option<u64> {
    (id.len() == 10 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u64::from_str_radix(id, 16).ok())?
}

/// IPv4 first, then IPv6, each ascending: a stable pick for probes.
fn sorted(mut ips: Vec<IpAddr>) -> Vec<IpAddr> {
    ips.sort_by_key(|ip| (ip.is_ipv6(), *ip));
    ips.dedup();
    ips
}

#[derive(Default)]
struct Member<'a> {
    ips: Vec<IpAddr>,
    directory: Option<&'a str>,
}

fn candidates<'a>(
    client: &mut impl Client,
    network: &'a Network,
    nwid: u64,
    local: Option<u64>,
) -> Option<BTreeMap<u64, Member<'a>>> {
    let mut members = BTreeMap::<_, Member>::new();
    if let Some(devices) = &network.devices {
        for device in devices {
            if let Some(node) = hex(&device.id) {
                let ips = device
                    .addresses
                    .iter()
                    .filter_map(|a| a.parse().ok())
                    .collect();
                let member = members.entry(node).or_insert_with(|| Member {
                    directory: raw_name(device),
                    ips: Vec::new(),
                });
                member.ips = sorted(ips);
            }
        }
    } else {
        let device = network.interface.as_deref()?;
        for seen in client.neighbors(&[device])? {
            if let Some((ip, mac)) = neighbors::usable(network, &seen)
                && let Some(node) = stilra_network_api::zerotier::node(mac, nwid)
            {
                members.entry(node).or_default().ips.push(ip);
            }
        }
        for Member { ips, .. } in members.values_mut() {
            *ips = sorted(std::mem::take(ips));
        }
    }
    // The controller is the network ID's top 40 bits; neither it nor this
    // device is "another member".
    members.retain(|node, _| Some(*node) != local && *node != nwid >> 24);
    Some(members)
}

fn presence(counters: Option<&Counters>) -> Presence {
    match counters {
        Some(c) if c.alive > 0 => Presence::Online,
        Some(c) if c.dead > 0 => Presence::Unreachable,
        _ => Presence::Unknown,
    }
}

impl Live {
    /// The member list for one connected network, or None when neither the
    /// neighbor cache nor a directory can say who is on it.
    pub(super) fn peers(
        &mut self,
        client: &mut impl Client,
        network: &Network,
        local: Option<&str>,
        nicknames: &Nicknames,
        now: Moment,
    ) -> Option<Peers> {
        if !network.connected {
            return None;
        }
        let nwid = mac::network(&network.id)?;
        let members = candidates(client, network, nwid, local.and_then(hex))?;
        let ids: Vec<u64> = members.keys().copied().collect();
        let first: Vec<IpAddr> = ids
            .iter()
            .filter_map(|node| members[node].ips.first().copied())
            .collect();

        let metrics = client.metrics().ok();
        let probes = if self.probing {
            client.probe(&first)
        } else {
            Vec::new()
        };
        let mut reached = probes.into_iter();
        let mut probe_of = HashMap::new();
        for node in &ids {
            if !members[node].ips.is_empty() {
                probe_of.insert(*node, reached.next());
            }
        }

        if self.probing {
            self.lookup_unnamed(client, nicknames, &members, now);
        }

        let mut list: Vec<Peer> = ids
            .iter()
            .map(|node| {
                let id = mac::node_text(*node);
                let counters = metrics.as_ref().and_then(|m| m.peers.get(node));
                let state = presence(counters);
                let window = counters.and_then(|c| {
                    let earlier = self.previous.as_ref().and_then(|m| m.peers.get(node));
                    c.latency_ms(earlier)
                });
                match (state, window) {
                    (Presence::Online, Some(ms)) => {
                        self.latency.insert(*node, ms);
                    }
                    (Presence::Online, None) => {}
                    _ => {
                        self.latency.remove(node);
                    }
                }
                let directory = members[node].directory;
                let announced = self.cache.name(*node);
                Peer {
                    name: names::resolve(&id, nicknames.get(&id), directory, announced),
                    discovered: names::resolve(&id, None, directory, announced),
                    addresses: members[node].ips.iter().map(IpAddr::to_string).collect(),
                    presence: state,
                    latency_ms: self.latency.get(node).copied(),
                    reach: probe_of.get(node).copied().flatten(),
                    id,
                }
            })
            .collect();
        self.latency.retain(|node, _| members.contains_key(node));
        // Rows keep a stable order by what the user reads, not by IP or arrival.
        list.sort_by_cached_key(|peer| (peer.name.text.to_lowercase(), peer.id.clone()));
        let available = metrics.is_some();
        if let Some(metrics) = metrics {
            self.previous = Some(metrics);
        }
        Some(Peers {
            list,
            metrics: available,
        })
    }

    /// Ask a few unnamed, due devices what they call themselves.
    fn lookup_unnamed(
        &mut self,
        client: &mut impl Client,
        nicknames: &Nicknames,
        members: &BTreeMap<u64, Member<'_>>,
        now: Moment,
    ) {
        let due: Vec<(u64, IpAddr)> = members
            .iter()
            .filter(|(node, member)| {
                let id = mac::node_text(**node);
                nicknames.get(&id).is_none()
                    && member.directory.is_none()
                    && self.cache.due(**node, now)
            })
            .filter_map(|(node, member)| Some((*node, *member.ips.first()?)))
            .take(LOOKUPS_PER_TICK)
            .collect();
        if due.is_empty() {
            return;
        }
        let ips: Vec<IpAddr> = due.iter().map(|(_, ip)| *ip).collect();
        let answers = client.lookup(&ips);
        for (index, (node, _)) in due.into_iter().enumerate() {
            match answers.get(index).cloned().flatten() {
                Some((name, via)) => self.cache.found(node, name, via, now),
                None => self.cache.missed(node, now),
            }
        }
    }
}

/// The directory's own name, even after a nickname replaced `Device::name`.
fn raw_name(device: &Device) -> Option<&str> {
    match &device.directory_name {
        Some(raw) => Some(raw),
        None if device.name_source == Source::Nickname => None,
        None => named(device),
    }
}

fn named(device: &Device) -> Option<&str> {
    (!device.name.is_empty() && device.name != device.id).then_some(device.name.as_str())
}

/// Replace each directory device's name with the best available one.
pub(super) fn present(network: &mut Network, nicknames: &Nicknames) {
    let Some(devices) = &mut network.devices else {
        return;
    };
    for device in devices {
        let raw = raw_name(device).map(str::to_owned);
        device.directory_name = raw.clone();
        let name = names::resolve(&device.id, nicknames.get(&device.id), raw.as_deref(), None);
        // A device with neither keeps its full ID, as the directory already shows.
        if name.source != Source::Id {
            device.name = name.text;
        }
        device.name_source = name.source;
    }
}

#[cfg(test)]
mod tests;
