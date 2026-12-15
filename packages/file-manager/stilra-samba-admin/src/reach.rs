//! The networks this computer is on while something is shared, as the share
//! guard sees them: name, kind, this computer's addresses and which shares
//! each one reaches. The guard writes it at runtime; owners read their part
//! in their view. Nothing shared means no guard and no list.
use std::net::IpAddr;
use stilra_json::{Dict, Style, Value, dumps, parse};

use super::network::Network;

pub const REACH: &str = "/run/stilra-share-guard/networks.json";
const MAX_NETWORKS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Wifi,
    Ethernet,
    ZeroTier,
}

impl Kind {
    fn text(self) -> &'static str {
        match self {
            Self::Wifi => "wifi",
            Self::Ethernet => "ethernet",
            Self::ZeroTier => "zerotier",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reachable {
    pub kind: Kind,
    /// The key to trust or match; `None` while the network is not identified.
    pub network: Option<Network>,
    /// NetworkManager's profile name, or the ZeroTier network's name.
    pub name: String,
    pub interface: String,
    /// This computer's addresses there, IPv4 first.
    pub addresses: Vec<IpAddr>,
    /// ZeroTier only: whether the network is PRIVATE (members approved).
    pub zerotier_private: Option<bool>,
    /// Shares that accept connections over it right now.
    pub shares: Vec<String>,
}

impl Reachable {
    fn value(&self) -> Value {
        let mut row = Dict::new();
        row.insert("kind", Value::Str(self.kind.text().into()));
        if let Some(network) = &self.network {
            row.insert("network", Value::Str(network.to_string()));
        }
        row.insert("name", Value::Str(self.name.clone()));
        row.insert("interface", Value::Str(self.interface.clone()));
        let addresses = self.addresses.iter().map(|a| Value::Str(a.to_string()));
        row.insert("addresses", Value::List(addresses.collect()));
        if let Some(private) = self.zerotier_private {
            row.insert("private", Value::Bool(private));
        }
        let shares = self.shares.iter().map(|s| Value::Str(s.clone()));
        row.insert("shares", Value::List(shares.collect()));
        Value::Dict(row)
    }

    fn from_value(row: &Value) -> Option<Self> {
        let strings = |key| -> Option<Vec<String>> {
            row.get(key)
                .items()
                .iter()
                .map(|v| Some(v.as_str()?.to_owned()))
                .collect()
        };
        Some(Self {
            kind: [Kind::Wifi, Kind::Ethernet, Kind::ZeroTier]
                .into_iter()
                .find(|k| Some(k.text()) == row.get("kind").as_str())?,
            network: match row.get("network") {
                Value::Null => None,
                key => Some(Network::parse(key.as_str()?)?),
            },
            name: row
                .get("name")
                .as_str()?
                .chars()
                .filter(|c| !c.is_control())
                .take(64)
                .collect(),
            interface: row.get("interface").as_str()?.into(),
            addresses: strings("addresses")?
                .iter()
                .map(|a| a.parse().ok())
                .collect::<Option<_>>()?,
            zerotier_private: match row.get("private") {
                Value::Null => None,
                Value::Bool(private) => Some(*private),
                _ => return None,
            },
            shares: strings("shares")?,
        })
    }
}

pub fn to_value(list: &[Reachable]) -> Option<Value> {
    (list.len() <= MAX_NETWORKS).then(|| Value::List(list.iter().map(Reachable::value).collect()))
}

pub fn from_value(value: &Value) -> Option<Vec<Reachable>> {
    let Value::List(rows) = value else {
        return None;
    };
    (rows.len() <= MAX_NETWORKS).then_some(())?;
    rows.iter().map(Reachable::from_value).collect()
}

pub fn encode(list: &[Reachable]) -> Option<String> {
    Some(dumps(&to_value(list)?, Style::Indent) + "\n")
}

pub fn decode(bytes: &[u8]) -> Option<Vec<Reachable>> {
    from_value(&parse(bytes).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn networks_round_trip_with_addresses_and_type() {
        let list = vec![
            Reachable {
                kind: Kind::Ethernet,
                network: Network::parse(
                    "ethernet:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:02:00:00:00:00:09",
                ),
                name: "Home".into(),
                interface: "eth0".into(),
                addresses: vec!["192.168.0.146".parse().unwrap(), "fe80::1".parse().unwrap()],
                zerotier_private: None,
                shares: vec!["Photos".into()],
            },
            Reachable {
                kind: Kind::ZeroTier,
                network: Some(Network::ZeroTier(0x8056_c2e2_1c00_0001)),
                name: "friends".into(),
                interface: "ztabc".into(),
                addresses: vec!["10.147.17.5".parse().unwrap()],
                zerotier_private: Some(true),
                shares: vec![],
            },
        ];
        let text = encode(&list).unwrap();
        assert_eq!(decode(text.as_bytes()), Some(list));
        assert!(decode(text.replace("192.168.0.146", "x").as_bytes()).is_none());
        assert!(decode(b"{}").is_none());
    }
}
