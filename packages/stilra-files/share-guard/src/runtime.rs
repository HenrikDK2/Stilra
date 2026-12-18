//! What the guard last computed, for the connection check. Root-only and in
//! /run: after a reboot or a guard crash it is missing and every connection
//! is refused until the guard has looked at the networks again.
use std::collections::{BTreeMap, BTreeSet};
use stilra_json::{Dict, Style, Value, dumps, parse};

use super::pairs::{Pair, Prefix};

pub const DIRECTORY: &str = "/run/stilra-share-guard";
pub const ALLOWED: &str = "/run/stilra-share-guard/allowed.json";
/// One interface name per line: where a share answers. Windows discovery
/// (samba-wsdd) advertises there and nowhere else.
pub const WSDD: &str = "/run/stilra-share-guard/wsdd-interfaces";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Allowed {
    pub shares: BTreeMap<String, BTreeSet<Pair>>,
    /// ZeroTier interface → network ID, to read node IDs from addresses.
    pub zerotier: BTreeMap<String, u64>,
    /// ZeroTier networks with an active bridge. A bridge may send any
    /// member's address, so addresses there identify no device.
    pub bridged: BTreeSet<u64>,
}

impl Allowed {
    /// The interfaces at least one share answers on, one per line. Names
    /// that are not plain interface names never reach a command line.
    pub fn interface_lines(&self) -> String {
        let names: BTreeSet<&str> = self
            .shares
            .values()
            .flatten()
            .map(|p| p.interface.as_str())
            .filter(|n| {
                (1..=15).contains(&n.len())
                    && n.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
                    && !n.starts_with('-')
            })
            .collect();
        names.into_iter().fold(String::new(), |mut text, name| {
            text.push_str(name);
            text.push('\n');
            text
        })
    }

    pub fn encode(&self) -> String {
        let mut shares = Dict::new();
        for (name, pairs) in &self.shares {
            let rows = pairs
                .iter()
                .map(|p| {
                    Value::List(vec![
                        Value::Str(p.interface.clone()),
                        Value::Str(p.prefix.address.to_string()),
                        Value::Int(p.prefix.length.into()),
                    ])
                })
                .collect();
            shares.insert(name.as_str(), Value::List(rows));
        }
        let mut zerotier = Dict::new();
        for (interface, network) in &self.zerotier {
            zerotier.insert(interface.as_str(), Value::Str(format!("{network:016x}")));
        }
        let mut root = Dict::new();
        root.insert("shares", Value::Dict(shares));
        root.insert("zerotier", Value::Dict(zerotier));
        let bridged = self.bridged.iter().map(|n| Value::Str(format!("{n:016x}")));
        root.insert("bridged", Value::List(bridged.collect()));
        dumps(&Value::Dict(root), Style::Compact)
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let root = parse(bytes).ok()?;
        let mut allowed = Self::default();
        for (name, rows) in root.get("shares").as_dict()?.iter() {
            let Value::List(rows) = rows else { return None };
            let pairs = rows
                .iter()
                .map(|row| {
                    let [interface, address, length] = row.items() else {
                        return None;
                    };
                    Some(Pair {
                        interface: interface.as_str()?.into(),
                        prefix: Prefix::new(
                            address.as_str()?.parse().ok()?,
                            u8::try_from(length.as_i64()?).ok()?,
                        )?,
                    })
                })
                .collect::<Option<_>>()?;
            allowed.shares.insert(name.as_str().into(), pairs);
        }
        for (interface, network) in root.get("zerotier").as_dict()?.iter() {
            let id = u64::from_str_radix(network.as_str()?, 16).ok()?;
            allowed.zerotier.insert(interface.as_str().into(), id);
        }
        let Value::List(bridged) = root.get("bridged") else {
            return None;
        };
        for network in bridged {
            allowed
                .bridged
                .insert(u64::from_str_radix(network.as_str()?, 16).ok()?);
        }
        Some(allowed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computed_state_round_trips() {
        let mut allowed = Allowed::default();
        allowed.shares.insert(
            "photos".into(),
            [Pair {
                interface: "ztabc".into(),
                prefix: Prefix::new("10.147.17.0".parse().unwrap(), 24).unwrap(),
            }]
            .into(),
        );
        allowed.shares.insert("empty".into(), BTreeSet::new());
        allowed
            .zerotier
            .insert("ztabc".into(), 0x8056_c2e2_1c00_0001);
        allowed.bridged.insert(0x8056_c2e2_1c00_0002);
        assert_eq!(Allowed::decode(allowed.encode().as_bytes()), Some(allowed));
        assert_eq!(Allowed::decode(b"{}"), None);
    }

    #[test]
    fn discovery_covers_only_interfaces_a_share_answers_on() {
        let pair = |name: &str| Pair {
            interface: name.into(),
            prefix: Prefix::new("10.0.0.0".parse().unwrap(), 24).unwrap(),
        };
        let mut allowed = Allowed::default();
        assert_eq!(
            allowed.interface_lines(),
            "",
            "fail closed with nothing shared"
        );
        allowed
            .shares
            .insert("a".into(), [pair("ztabc"), pair("-i")].into());
        allowed.shares.insert(
            "b".into(),
            [pair("ztabc"), pair("eth0"), pair("x y")].into(),
        );
        allowed.shares.insert("empty".into(), BTreeSet::new());
        assert_eq!(allowed.interface_lines(), "eth0\nztabc\n");
    }
}
