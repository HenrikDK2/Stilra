//! Firewall set contents. The NixOS module declares the sets empty and the
//! rules that use them; the guard only replaces elements. Each update writes
//! bans before allows, so a refill after a firewall reload never admits a
//! banned source, and an empty allow set drops every SMB connection.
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
    for pair in allow {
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

fn nft_set(out: &mut String, name: &str, items: &[String]) {
    let _ = writeln!(out, "flush set {TABLE} {name}");
    if !items.is_empty() {
        let _ = writeln!(out, "add element {TABLE} {name} {{ {} }}", items.join(", "));
    }
}

fn nft(elements: &Elements) -> String {
    let mut out = String::new();
    nft_set(&mut out, "stilra-ban4", &elements.ban4);
    nft_set(&mut out, "stilra-ban6", &elements.ban6);
    nft_set(&mut out, "stilra-banmac", &elements.banmac);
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

fn ipset(elements: &Elements) -> String {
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

/// Input for `nft -f -` or `ipset restore`.
pub fn script(
    backend: Backend,
    drops: &[Drop],
    zerotier_networks: &[u64],
    allow: &BTreeSet<Pair>,
) -> String {
    let e = elements(drops, zerotier_networks, allow);
    match backend {
        Backend::Nftables => nft(&e),
        Backend::Iptables => ipset(&e),
    }
}

#[cfg(test)]
mod tests;
