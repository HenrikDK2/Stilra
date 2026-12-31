//! Firewall set contents. The NixOS module declares the sets empty and the
//! rules that use them; the guard only replaces elements. Each update writes
//! bans before allows, in separate transactions so a refused allow list never
//! keeps a ban from applying, and an empty allow set drops every SMB
//! connection. Allow sets are interval sets, which refuse overlapping
//! prefixes: each interface keeps only prefixes no wider prefix covers.
use std::{
    collections::{BTreeMap, BTreeSet},
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};
use stilra_samba_admin_api::devices::Device;

use super::{
    pairs::{Pair, Prefix},
    zerotier,
};

mod format;

use format::{write_ipset_allows, write_ipset_bans, write_nft_allows, write_nft_bans};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Backend {
    Nftables,
    /// iptables with ipset.
    Iptables,
}

pub const TABLE: &str = "inet nixos-fw";

/// A banned or blocked device; `secs` is `None` for a permanent ban.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Drop {
    pub device: Device,
    pub secs: Option<u64>,
}

#[derive(Default)]
pub(super) struct Elements<'a> {
    pub(super) ban4: BTreeMap<Ipv4Addr, Option<u64>>,
    pub(super) ban6: BTreeMap<Ipv6Addr, Option<u64>>,
    pub(super) banmac: BTreeMap<[u8; 6], Option<u64>>,
    pub(super) allow4: Vec<(&'a str, Prefix)>,
    pub(super) allow6: Vec<(&'a str, Prefix)>,
}

/// Merge a duplicate drop target: permanent (`None`) always wins over a
/// temporary block, and between two temporary blocks the longer timeout wins.
#[inline]
fn merge_timeout(existing: &mut Option<u64>, incoming: Option<u64>) {
    *existing = match (*existing, incoming) {
        (None, _) | (_, None) => None,
        (Some(a), Some(b)) => Some(a.max(b)),
    };
}

fn insert_drop<K: Ord>(map: &mut BTreeMap<K, Option<u64>>, key: K, secs: Option<u64>) {
    map.entry(key)
        .and_modify(|current| merge_timeout(current, secs))
        .or_insert(secs);
}

fn elements<'a>(
    drops: &[Drop],
    zerotier_networks: &[u64],
    allow: &'a BTreeSet<Pair>,
) -> Elements<'a> {
    let mut out = Elements::default();
    for drop in drops {
        if drop.secs == Some(0) {
            continue;
        }
        match drop.device {
            Device::Ip(IpAddr::V4(ip)) => insert_drop(&mut out.ban4, ip, drop.secs),
            Device::Ip(IpAddr::V6(ip)) => insert_drop(&mut out.ban6, ip, drop.secs),
            Device::Mac(mac) => insert_drop(&mut out.banmac, mac, drop.secs),
            Device::ZeroTier(node) => {
                for network in zerotier_networks {
                    insert_drop(&mut out.banmac, zerotier::mac(node, *network), drop.secs);
                }
            }
        }
    }
    for pair in collapse(allow) {
        if pair.prefix.address.is_ipv4() {
            out.allow4.push((pair.interface.as_str(), pair.prefix));
        } else {
            out.allow6.push((pair.interface.as_str(), pair.prefix));
        }
    }
    out
}

/// The pairs of `allow` without any whose prefix another pair of the same
/// interface covers (equal prefixes count once).
pub fn collapse(allow: &BTreeSet<Pair>) -> Vec<&Pair> {
    let mut sorted: Vec<&Pair> = allow.iter().collect();
    sorted.sort_by_key(|pair| (&pair.interface, pair.prefix.length));
    let mut kept: Vec<&Pair> = Vec::new();
    for pair in sorted {
        // perf-ok: small bounded `kept`; linear scan beats building an index
        let covered = kept.iter().any(|wider| {
            wider.interface == pair.interface
                && wider.prefix.address.is_ipv4() == pair.prefix.address.is_ipv4()
                && wider.prefix.covers(&pair.prefix)
        });
        if !covered {
            kept.push(pair);
        }
    }
    kept.sort();
    kept
}

/// Write ban and allow scripts into caller-provided buffers (clearing them first).
pub fn write_scripts_into(
    backend: Backend,
    drops: &[Drop],
    zerotier_networks: &[u64],
    allow: &BTreeSet<Pair>,
    bans_out: &mut String,
    allows_out: &mut String,
) {
    bans_out.clear();
    allows_out.clear();
    let e = elements(drops, zerotier_networks, allow);
    match backend {
        Backend::Nftables => {
            write_nft_bans(bans_out, &e);
            write_nft_allows(allows_out, &e);
        }
        Backend::Iptables => {
            write_ipset_bans(bans_out, &e);
            write_ipset_allows(allows_out, &e);
        }
    }
}

/// Inputs for `nft -f -` or `ipset restore`: the ban sets, then the allow
/// sets, to apply as two transactions in this order.
pub fn scripts(
    backend: Backend,
    drops: &[Drop],
    zerotier_networks: &[u64],
    allow: &BTreeSet<Pair>,
) -> [String; 2] {
    let mut bans = String::new();
    let mut allows = String::new();
    write_scripts_into(
        backend,
        drops,
        zerotier_networks,
        allow,
        &mut bans,
        &mut allows,
    );
    [bans, allows]
}

/// Both inputs in one.
pub fn script(
    backend: Backend,
    drops: &[Drop],
    zerotier_networks: &[u64],
    allow: &BTreeSet<Pair>,
) -> String {
    let [mut bans, allows] = scripts(backend, drops, zerotier_networks, allow);
    bans.push_str(&allows);
    bans
}

/// Write the script that empties allow sets only into `out` without allocating
/// when `out` has sufficient capacity.
#[inline]
pub fn write_close_allows(backend: Backend, out: &mut String) {
    out.clear();
    let empty = Elements::default();
    match backend {
        Backend::Nftables => write_nft_allows(out, &empty),
        Backend::Iptables => write_ipset_allows(out, &empty),
    }
}

/// Empties the allow sets only: what a refused update falls back to.
pub fn close_allows(backend: Backend) -> String {
    let mut out = String::new();
    write_close_allows(backend, &mut out);
    out
}

#[cfg(test)]
mod tests;
