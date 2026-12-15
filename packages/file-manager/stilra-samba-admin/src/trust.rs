//! Local networks an owner marked private. Root-owned and written only by the
//! helper, so Files cannot widen access by editing a file.
use super::network::Network;
use stilra_json::{Dict, Style, Value, dumps, parse};

pub const NETWORKS: &str = "/var/lib/stilra-samba/networks";
pub const MAX_TRUSTED: usize = 64;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Trusted {
    pub network: Network,
    /// Display only. Never used to match a network.
    pub name: String,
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
            (fields.len() == 2).then_some(())?;
            Some(Trusted {
                network: Network::parse(row.get("network").as_str()?)?,
                name: row.get("name").as_str()?.into(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    valid(&list).then_some(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_named_local_networks_round_trip() {
        let home = Trusted {
            network: Network::parse("wifi:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:486f6d65").unwrap(),
            name: "Home".into(),
        };
        let text = encode(std::slice::from_ref(&home)).unwrap();
        assert_eq!(decode(text.as_bytes()), Some(vec![home.clone()]));
        assert!(encode(&[home.clone(), home.clone()]).is_none());
        let zerotier = Trusted {
            network: Network::ZeroTier(1),
            name: "Friends".into(),
        };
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
}
