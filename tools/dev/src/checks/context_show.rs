//! Rendering contracts with their required closure, and the retained-context manifest.

use super::context::{Entry, Index, closure};
use crate::common::{Result, sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

/// A string the way Python's `json.dumps(ensure_ascii=False)` writes it.
fn quote(text: &str) -> String {
    let mut out = String::from("\"");

    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }

    out.push('"');

    out
}

/// Metadata and body hashed together, so changed dependency/related rules invalidate reuse.
pub fn digest(entry: &Entry) -> String {
    let mut fields: BTreeMap<&str, String> = BTreeMap::new();

    fields.insert("kind", quote(&entry.kind));
    fields.insert("file", quote(&entry.file));
    fields.insert("body", quote(&entry.body));

    if let Some(heading) = &entry.heading {
        fields.insert("heading", quote(heading));
    }

    for (name, values) in &entry.meta {
        let items: Vec<String> = values.iter().map(|v| quote(v)).collect();

        fields.insert(name, format!("[{}]", items.join(", ")));
    }

    let parts: Vec<String> = fields
        .iter()
        .map(|(key, value)| format!("{}: {value}", quote(key)))
        .collect();

    sha256::hex(format!("{{{}}}", parts.join(", ")).as_bytes())
}

pub fn location(entry: &Entry) -> String {
    format!("{}:{}-{}", entry.file, entry.start, entry.end)
}

/// Text for `ids` plus required dependencies, once each, and the manifest (id, digest) in order.
pub fn render(
    index: &Index,
    ids: &[String],
    known: &HashMap<String, String>,
) -> Result<(String, Vec<(String, String)>)> {
    let order = closure(index, ids)?;
    let manifest: Vec<(String, String)> = order
        .iter()
        .map(|id| (id.clone(), digest(&index.map[id])))
        .collect();
    let listed: HashSet<&String> = order.iter().collect();
    let mut out = format!("Requested: {}\n", ids.join(", "));
    let mut seen = HashSet::new();
    let mut related = std::collections::BTreeSet::new();

    for (id, hash) in &manifest {
        let entry = &index.map[id];

        let _ = write!(out, "\n--- {id} | {} ---\n", location(entry));

        if known.get(id) == Some(hash) {
            out.push_str(
                "Unchanged; text omitted ONLY because caller asserted retained context.\n",
            );
        } else if seen.insert((entry.file.clone(), entry.start, entry.end)) {
            out.push_str(&entry.body);
        } else {
            out.push_str("Same source section already emitted.\n");
        }

        related.extend(
            entry
                .related
                .iter()
                .filter(|dep| !listed.contains(dep))
                .cloned(),
        );
    }

    if !related.is_empty() {
        let _ = write!(
            out,
            "\nRelated (lookup if affected): {}\n",
            related.into_iter().collect::<Vec<_>>().join(", ")
        );
    }

    Ok((out, manifest))
}

/// The manifest as `json.dump(indent=2)` plus a newline.
pub fn manifest_text(manifest: &[(String, String)]) -> String {
    let rows: Vec<String> = manifest
        .iter()
        .map(|(id, hash)| format!("    {}: {}", quote(id), quote(hash)))
        .collect();
    let body = if rows.is_empty() {
        "{}".to_string()
    } else {
        format!("{{\n{}\n  }}", rows.join(",\n"))
    };

    format!("{{\n  \"version\": 1,\n  \"contracts\": {body}\n}}\n")
}
