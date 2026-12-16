//! Firewall set contents. The NixOS module declares the sets empty and the
//! rules that use them; the guard only replaces elements. Each update writes
//! bans before allows, in separate transactions so a refused allow list never
//! keeps a ban from applying, and an empty allow set drops every SMB
//! connection. Allow sets are interval sets, which refuse overlapping
//! prefixes: each interface keeps only prefixes no wider prefix covers.
use std::{collections::BTreeSet, fmt::Write, net::IpAddr};
use stilra_samba_admin::{devices::Device, network::format_mac};

use super::{pairs::Pair, zerotier};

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
struct Elements {
    ban4: Vec<String>,
    ban6: Vec<String>,
    banmac: Vec<String>,
    allow4: Vec<(String, String)>,
    allow6: Vec<(String, String)>,
}

fn elements(drops: &[Drop], zerotier_networks: &[u64], allow: &BTreeSet<Pair>) -> Elements {
    let mut out = Elements::default();
    for drop in drops {
        // perf-ok: one ban entry per dropped device; each pushed String is the output itself.
        let timeout = drop
            .secs
            .map_or(String::new(), |s| format!(" timeout {s}s"));
        match drop.device {
            Device::Ip(IpAddr::V4(ip)) => out.ban4.push(format!("{ip}{timeout}")),
            Device::Ip(IpAddr::V6(ip)) => out.ban6.push(format!("{ip}{timeout}")),
            Device::Mac(mac) => out.banmac.push(format!("{}{timeout}", format_mac(&mac))),
            Device::ZeroTier(node) => {
                for network in zerotier_networks {
                    let mac = zerotier::mac(node, *network);
                    out.banmac.push(format!("{}{timeout}", format_mac(&mac)));
                }
            }
        }
    }
    for pair in collapse(allow) {
        let net = format!("{}/{}", pair.prefix.address, pair.prefix.length);
        let list = if pair.prefix.address.is_ipv4() {
            &mut out.allow4
        } else {
            &mut out.allow6
        };
        list.push((pair.interface.clone(), net));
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

fn nft_set(out: &mut String, name: &str, items: &[String]) {
    let _ = writeln!(out, "flush set {TABLE} {name}");
    if !items.is_empty() {
        let _ = writeln!(out, "add element {TABLE} {name} {{ {} }}", items.join(", "));
    }
}

fn nft_bans(elements: &Elements) -> String {
    let mut out = String::new();
    nft_set(&mut out, "stilra-ban4", &elements.ban4);
    nft_set(&mut out, "stilra-ban6", &elements.ban6);
    nft_set(&mut out, "stilra-banmac", &elements.banmac);
    out
}

fn nft_allows(elements: &Elements) -> String {
    let mut out = String::new();
    let pairs = |list: &[(String, String)]| -> Vec<String> {
        list.iter().map(|(i, n)| format!("\"{i}\" . {n}")).collect()
    };
    nft_set(&mut out, "stilra-allow4", &pairs(&elements.allow4));
    nft_set(&mut out, "stilra-allow6", &pairs(&elements.allow6));
    out
}

fn ipset_set(out: &mut String, name: &str, kind: &str, items: &[String]) {
    let staged = format!("{name}-next");
    let _ = writeln!(out, "create {staged} {kind} -exist\nflush {staged}");
    for item in items {
        let _ = writeln!(out, "add {staged} {item}");
    }
    let _ = writeln!(out, "swap {staged} {name}\ndestroy {staged}");
}

fn ipset_bans(elements: &Elements) -> String {
    let permanent = |list: &[String]| -> Vec<String> {
        list.iter()
            .map(|item| {
                if item.contains(" timeout ") {
                    item.trim_end_matches('s').to_owned()
                } else {
                    format!("{item} timeout 0")
                }
            })
            .collect()
    };
    let mut out = String::new();
    ipset_set(
        &mut out,
        "stilra-ban4",
        "hash:ip family inet timeout 0",
        &permanent(&elements.ban4),
    );
    ipset_set(
        &mut out,
        "stilra-ban6",
        "hash:ip family inet6 timeout 0",
        &permanent(&elements.ban6),
    );
    ipset_set(
        &mut out,
        "stilra-banmac",
        "hash:mac timeout 0",
        &permanent(&elements.banmac),
    );
    out
}

fn ipset_allows(elements: &Elements) -> String {
    let mut out = String::new();
    let pairs = |list: &[(String, String)]| -> Vec<String> {
        list.iter().map(|(i, n)| format!("{n},{i}")).collect()
    };
    ipset_set(
        &mut out,
        "stilra-allow4",
        "hash:net,iface family inet",
        &pairs(&elements.allow4),
    );
    ipset_set(
        &mut out,
        "stilra-allow6",
        "hash:net,iface family inet6",
        &pairs(&elements.allow6),
    );
    out
}

/// Inputs for `nft -f -` or `ipset restore`: the ban sets, then the allow
/// sets, to apply as two transactions in this order.
pub fn scripts(
    backend: Backend,
    drops: &[Drop],
    zerotier_networks: &[u64],
    allow: &BTreeSet<Pair>,
) -> [String; 2] {
    let e = elements(drops, zerotier_networks, allow);
    match backend {
        Backend::Nftables => [nft_bans(&e), nft_allows(&e)],
        Backend::Iptables => [ipset_bans(&e), ipset_allows(&e)],
    }
}

/// Both inputs in one.
pub fn script(
    backend: Backend,
    drops: &[Drop],
    zerotier_networks: &[u64],
    allow: &BTreeSet<Pair>,
) -> String {
    scripts(backend, drops, zerotier_networks, allow).concat()
}

/// Empties the allow sets only: what a refused update falls back to.
pub fn close_allows(backend: Backend) -> String {
    scripts(backend, &[], &[], &BTreeSet::new())[1].clone()
}

#[cfg(test)]
mod tests;
