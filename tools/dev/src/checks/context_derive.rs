//! Derived contract entries: sections of behavior/trace docs the index does not list.

use super::context::{Entry, Index, body_of, headings, read_lines};
use crate::common::Result;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// Sections of behavior/trace contracts missing from the index get a derived entry
/// (id `derived.<file>.<slug>`), so the index never goes stale on new headings.
pub fn derive_entries(root: &Path, index: &mut Index) -> Result<()> {
    let mut paths: Vec<_> = std::fs::read_dir(root.join("docs/behavior"))
        .map_err(|e| format!("docs/behavior: {e}"))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("behavior-") && n.ends_with(".md"))
        })
        .collect();

    paths.sort();
    paths.extend(
        ["trace-contract.md", "trace-resources.md"]
            .map(|name| root.join("docs/performance").join(name)),
    );

    for path in paths {
        let file = path
            .strip_prefix(root)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        let rows: Vec<&Entry> = index
            .iter()
            .map(|(_, entry)| entry)
            .filter(|entry| entry.file == file)
            .collect();

        if rows.iter().any(|row| row.heading.is_none()) {
            continue;
        }

        let known: HashSet<String> = rows.iter().filter_map(|row| row.heading.clone()).collect();
        let text = read_lines(&path)?;
        let lines: Vec<&str> = text.lines().collect();
        let found = headings(&lines)?;
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let stem = name.trim_end_matches(".md");
        let mut added = Vec::new();

        for (n, (start, title)) in found.iter().enumerate() {
            if known.contains(title) {
                continue;
            }

            let end = found.get(n + 1).map_or(lines.len(), |next| next.0);
            let slug: String = title
                .to_lowercase()
                .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("-");
            let kind = if name.starts_with("behavior-") {
                "spec"
            } else {
                "trace"
            };

            added.push((
                format!(
                    "derived.{}.{slug}",
                    stem.strip_prefix("behavior-").unwrap_or(stem)
                ),
                Entry {
                    kind: kind.to_string(),
                    file: file.clone(),
                    heading: Some(title.clone()),
                    requires: Vec::new(),
                    related: Vec::new(),
                    aliases: Vec::new(),
                    meta: BTreeMap::new(),
                    start: start + 1,
                    end,
                    body: body_of(&lines, *start, end),
                },
            ));
        }

        for (id, entry) in added {
            index.insert(id, entry);
        }
    }

    Ok(())
}
