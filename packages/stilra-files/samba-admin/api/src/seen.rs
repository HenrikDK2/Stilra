//! ZeroTier networks this computer has joined, as a read-only helper
//! operation reports them before anything is shared. Only a name, the
//! network ID and whether members need approval cross the boundary: never
//! the token, addresses, members or ZeroTier's own error text.
use std::collections::BTreeSet;
use stilra_json::{Dict, Style, Value, dumps, parse};

use super::network::Network;

/// The most output a caller reads from the helper.
pub const LIMIT: usize = 64 * 1024;
const MAX_ROWS: usize = 32;
const MAX_NAME: usize = 64;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Seen {
    pub network: Network,
    pub name: String,
    /// Members need approval. Unknown counts as not private.
    pub private: bool,
}

/// Printable text only: no control, line-break, zero-width or
/// bidirectional-override characters.
pub fn clean(name: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c,
                '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    name.chars()
        .filter(|c| !hidden(*c))
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_NAME)
        .collect()
}

fn row(id: &str, name: &str, private: bool) -> Option<Seen> {
    let network = Network::parse(&format!("zerotier:{id}"))?;
    Some(Seen {
        network,
        name: clean(name),
        private,
    })
}

fn collect(rows: impl Iterator<Item = Seen>) -> Vec<Seen> {
    let mut ids = BTreeSet::new();
    rows.filter(|seen| ids.insert(seen.network.clone()))
        .take(MAX_ROWS)
        .collect()
}

/// From ZeroTier's `GET /network`: joined networks that are up.
pub fn from_api(body: &[u8]) -> Vec<Seen> {
    let Ok(Value::List(rows)) = parse(body) else {
        return Vec::new();
    };
    collect(rows.iter().filter_map(|r| {
        (r.get("status").as_str()? == "OK").then_some(())?;
        row(
            r.get("id").as_str()?,
            r.get("name").as_str().unwrap_or_default(),
            r.get("type").as_str() == Some("PRIVATE"),
        )
    }))
}

pub fn encode(list: &[Seen]) -> String {
    let rows = list.iter().take(MAX_ROWS).map(|seen| {
        let mut row = Dict::new();
        let id = seen.network.to_string();
        row.insert("id", Value::Str(id.trim_start_matches("zerotier:").into()));
        row.insert("name", Value::Str(clean(&seen.name)));
        row.insert("private", Value::Bool(seen.private));
        Value::Dict(row)
    });
    dumps(&Value::List(rows.collect()), Style::Indent) + "\n"
}

/// Whatever fails the checks is dropped; a malformed reply is empty.
pub fn decode(bytes: &[u8]) -> Vec<Seen> {
    if bytes.len() > LIMIT {
        return Vec::new();
    }
    let Ok(Value::List(rows)) = parse(bytes) else {
        return Vec::new();
    };
    collect(rows.iter().filter_map(|r| {
        row(
            r.get("id").as_str()?,
            r.get("name").as_str().unwrap_or_default(),
            r.get("private").as_bool().unwrap_or(false),
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_name_id_and_type_survive_and_odd_rows_are_dropped() {
        let body = br#"[
          {"id":"8056c2e21c000001","name":"fri\u202eends\u0007","status":"OK","type":"PRIVATE",
           "authToken":"secret","assignedAddresses":["10.1.1.1/24"],"portError":"quoted"},
          {"id":"8056c2e21c000002","name":"open","status":"OK","type":"PUBLIC"},
          {"id":"8056c2e21c000003","name":"unknown","status":"OK"},
          {"id":"8056C2E21C000004","name":"upper","status":"OK"},
          {"id":"short","name":"bad","status":"OK"},
          {"id":"8056c2e21c000005","name":"down","status":"ACCESS_DENIED"},
          {"id":"8056c2e21c000001","name":"again","status":"OK"}
        ]"#;
        let list = from_api(body);
        let names: Vec<_> = list.iter().map(|s| (s.name.as_str(), s.private)).collect();
        assert_eq!(
            names,
            [("friends", true), ("open", false), ("unknown", false)]
        );
        let text = encode(&list);
        for leaked in ["secret", "10.1.1.1", "quoted", "authToken"] {
            assert!(!text.contains(leaked));
        }
        assert_eq!(decode(text.as_bytes()), list);
    }

    #[test]
    fn rows_and_names_are_capped_and_garbage_is_empty() {
        let long = "n".repeat(500);
        let rows: Vec<String> = (0..80)
            .map(|i| format!(r#"{{"id":"8056c2e21c{i:06x}","name":"{long}","status":"OK"}}"#))
            .collect();
        let list = from_api(format!("[{}]", rows.join(",")).as_bytes());
        assert_eq!(list.len(), MAX_ROWS);
        assert!(list.iter().all(|s| s.name.chars().count() == MAX_NAME));
        assert!(from_api(b"{}").is_empty() && decode(b"nonsense").is_empty());
        assert!(decode(&vec![b' '; LIMIT + 1]).is_empty());
        assert_eq!(clean("a\u{200e}b\n c "), "ab c");
    }
}
