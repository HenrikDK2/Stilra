//! Local networks an owner marked private. Root-owned: the helper adds and
//! removes entries, the share guard records each new entry's fingerprint and
//! router key once (see [`crate::fingerprint`]). Files cannot widen access by
//! editing a file.
use super::{
    fingerprint::{Anchor, Fingerprint, Strength},
    network::Network,
};
use stilra_json::{Dict, Style, Value, dumps, parse};

pub const NETWORKS: &str = "/var/lib/stilra-samba/networks";
pub const MAX_TRUSTED: usize = 64;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Trusted {
    pub network: Network,
    /// Display only. Never used to match a network.
    pub name: String,
    /// What the network looked like, recorded when the guard first saw it
    /// after it was trusted. `None` until then; entries saved before
    /// fingerprints existed stay `None` and not `pending`: recognized by
    /// `network` alone.
    pub seen: Option<(Fingerprint, Anchor)>,
    /// Trusted just now and not recorded yet: unlike a legacy entry, it
    /// opens nothing until the guard records it.
    pub pending: bool,
    /// For a pending entry: the NetworkManager active connection the
    /// owner trusted it on, and when. The guard records only on that same
    /// connection, and drops the entry when it ends or [`PENDING_SECS`] pass.
    /// A pending entry without one is never recorded.
    pub bound: Option<(String, u64)>,
}

/// How long a pending entry waits to be recorded.
pub const PENDING_SECS: u64 = 10 * 60;

impl Trusted {
    pub fn new(network: Network, name: String) -> Self {
        Self {
            network,
            name,
            seen: None,
            pending: true,
            bound: None,
        }
    }

    /// Trusted just now on the active connection `connection`.
    pub fn on(network: Network, name: String, connection: String, at: u64) -> Self {
        Self {
            bound: Some((connection, at)),
            ..Self::new(network, name)
        }
    }

    /// Whether a pending entry may still be recorded from `connection` at `now`.
    pub fn open_to(&self, connection: &str, now: u64) -> bool {
        self.bound
            .as_ref()
            .is_some_and(|(path, at)| path == connection && now.saturating_sub(*at) < PENDING_SECS)
    }

    pub fn strength(&self) -> Strength {
        self.seen
            .as_ref()
            .map_or(Strength::Recognized, |(_, anchor)| anchor.strength())
    }
}

pub fn path(uid: u32) -> std::path::PathBuf {
    std::path::Path::new(NETWORKS).join(format!("{uid}.json"))
}

fn valid(list: &[Trusted]) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    list.len() <= MAX_TRUSTED
        && list.iter().all(|row| {
            row.network.local()
                && crate::people::display_name(&row.name)
                && seen.insert(&row.network)
        })
}

pub fn encode(list: &[Trusted]) -> Option<String> {
    let mut root = Dict::new();
    root.insert("private", to_value(list)?);
    Some(dumps(&Value::Dict(root), Style::Indent) + "\n")
}

pub fn to_value(list: &[Trusted]) -> Option<Value> {
    if !valid(list) {
        return None;
    }
    let rows = list
        .iter()
        .map(|row| {
            let mut dict = Dict::new();
            dict.insert("network", Value::Str(row.network.to_string()));
            dict.insert("name", Value::Str(row.name.clone()));
            if row.pending && row.seen.is_none() {
                dict.insert("pending", Value::Bool(true));
                if let Some((connection, at)) = &row.bound {
                    dict.insert("connection", Value::Str(connection.clone()));
                    dict.insert("granted", Value::Int(*at as i64));
                }
            }
            if let Some((fingerprint, anchor)) = &row.seen {
                dict.insert("fingerprint", fingerprint.to_value());
                dict.insert("anchor", Value::Str(anchor.to_string()));
            }
            Value::Dict(dict)
        })
        .collect();
    Some(Value::List(rows))
}

/// Unreadable or malformed trust is no trust: callers treat `None` as empty.
pub fn decode(bytes: &[u8]) -> Option<Vec<Trusted>> {
    let root = parse(bytes).ok()?;
    let Value::Dict(dict) = &root else {
        return None;
    };
    if dict.len() != 1 {
        return None;
    }
    from_value(root.get("private"))
}

pub fn from_value(value: &Value) -> Option<Vec<Trusted>> {
    let Value::List(rows) = value else {
        return None;
    };
    let list = rows
        .iter()
        .map(|row| {
            let Value::Dict(fields) = row else {
                return None;
            };
            let seen = match (row.get("fingerprint"), row.get("anchor")) {
                (Value::Null, Value::Null) => None,
                (fingerprint, anchor) => Some((
                    Fingerprint::from_value(fingerprint)?,
                    Anchor::parse(anchor.as_str()?)?,
                )),
            };
            let pending = match row.get("pending") {
                Value::Null => false,
                other => other.as_bool().filter(|p| *p && seen.is_none())?,
            };
            let bound = match (row.get("connection"), row.get("granted")) {
                (Value::Null, Value::Null) => None,
                (connection, granted) if pending => Some((
                    connection.as_str()?.to_owned(),
                    u64::try_from(granted.as_i64()?).ok()?,
                )),
                _ => return None,
            };
            let expected = if seen.is_some() {
                4
            } else {
                2 + usize::from(pending) + 2 * usize::from(bound.is_some())
            };
            (fields.len() == expected).then_some(())?;
            Some(Trusted {
                network: Network::parse(row.get("network").as_str()?)?,
                name: row.get("name").as_str()?.into(),
                seen,
                pending,
                bound,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    valid(&list).then_some(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[expect(
        clippy::redundant_clone,
        reason = "perf-ok: security code left unchanged; clone kept as reviewed"
    )]
    #[test]
    fn only_named_local_networks_round_trip() {
        let home = Trusted::new(
            Network::parse("wifi:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:486f6d65").unwrap(),
            "Home".into(),
        );
        let text = encode(std::slice::from_ref(&home)).unwrap();
        assert_eq!(decode(text.as_bytes()), Some(vec![home.clone()]));
        assert!(encode(&[home.clone(), home.clone()]).is_none());
        let zerotier = Trusted::new(Network::ZeroTier(1), "Friends".into());
        assert!(encode(&[zerotier]).is_none());
        for bad in [
            &b"{}"[..],
            b"{\"private\":[],\"extra\":1}",
            b"{\"private\":[{\"network\":\"wifi:x:00\",\"name\":\"A\"}]}",
            b"not json",
        ] {
            assert_eq!(decode(bad), None);
        }
        assert_eq!(decode(b"{\"private\":[]}"), Some(Vec::new()));
    }

    #[test]
    fn fresh_entries_are_pending_and_legacy_ones_are_not() {
        let net = "wifi:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:486f6d65";
        let fresh = Trusted::new(Network::parse(net).unwrap(), "Home".into());
        assert!(fresh.pending);
        let text = encode(std::slice::from_ref(&fresh)).unwrap();
        assert!(text.contains("\"pending\""));
        assert_eq!(decode(text.as_bytes()), Some(vec![fresh]));
        let legacy = format!("{{\"private\":[{{\"network\":\"{net}\",\"name\":\"Home\"}}]}}");
        let list = decode(legacy.as_bytes()).unwrap();
        assert!(!list[0].pending && list[0].seen.is_none());
        let twice = legacy.replace("\"name\"", "\"pending\":false,\"name\"");
        assert_eq!(decode(twice.as_bytes()), None);
    }

    #[test]
    fn a_grant_is_bound_to_its_connection_and_expires() {
        let net = "wifi:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:486f6d65";
        let bound = Trusted::on(
            Network::parse(net).unwrap(),
            "Home".into(),
            "/active/7".into(),
            1000,
        );
        let text = encode(std::slice::from_ref(&bound)).unwrap();
        assert_eq!(decode(text.as_bytes()), Some(vec![bound.clone()]));
        assert!(bound.open_to("/active/7", 1000 + PENDING_SECS - 1));
        assert!(!bound.open_to("/active/8", 1000));
        assert!(!bound.open_to("/active/7", 1000 + PENDING_SECS));
        let unbound = Trusted::new(Network::parse(net).unwrap(), "Home".into());
        assert!(!unbound.open_to("/active/7", 1000));
        // A connection field without a pending grant is malformed.
        let legacy = format!(
            "{{\"private\":[{{\"network\":\"{net}\",\"name\":\"Home\",\"connection\":\"/a\",\"granted\":1}}]}}"
        );
        assert_eq!(decode(legacy.as_bytes()), None);
    }

    #[test]
    fn an_empty_tls_key_never_decodes() {
        let net = "wifi:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:486f6d65";
        let text = format!(
            "{{\"private\":[{{\"network\":\"{net}\",\"name\":\"Home\",\"fingerprint\":{{}},\"anchor\":\"tls:\"}}]}}"
        );
        assert_eq!(decode(text.as_bytes()), None);
    }
}
