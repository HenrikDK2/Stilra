//! Read-only, deterministic context lookup over canonical Markdown: the index
//! (docs/context-index.json), contract closure, digests and rendering.

use super::context_derive::derive_entries;
use crate::common::Result;
use crate::common::json::Json;
use crate::common::rx::re;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

pub const KINDS: [&str; 6] = ["spec", "policy", "layout", "journey", "trace", "reference"];
const ALLOWED_KEYS: [&str; 6] = ["kind", "file", "heading", "requires", "related", "aliases"];

#[derive(Debug)]
pub struct Entry {
    pub kind: String,
    pub file: String,
    pub heading: Option<String>,
    pub requires: Vec<String>,
    pub related: Vec<String>,
    pub aliases: Vec<String>,
    /// Metadata exactly as the index gave it (keys present), for the digest.
    pub meta: BTreeMap<String, Vec<String>>,
    pub start: usize,
    pub end: usize,
    pub body: String,
}

/// Contracts in index order, then derived ones.
#[derive(Default, Debug)]
pub struct Index {
    pub order: Vec<String>,
    pub map: HashMap<String, Entry>,
}

impl Index {
    pub fn insert(&mut self, id: String, entry: Entry) {
        if self.map.insert(id.clone(), entry).is_none() {
            self.order.push(id);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Entry)> {
        self.order.iter().map(|id| (id, &self.map[id]))
    }
}

/// (line index, title) of every heading outside fenced blocks.
pub fn headings(lines: &[&str]) -> Result<Vec<(usize, String)>> {
    let fence = re(r"^ {0,3}(`{3,}|~{3,})");
    let heading = re(r"^ {0,3}#{1,6}\s+(.+?)\s*#*\s*$");
    let mut open: Option<String> = None;
    let mut found = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        if let Some(marker) = fence.captures(line) {
            let token = marker[1].to_string();

            match &open {
                None => open = Some(token),
                Some(current)
                    if token.as_bytes()[0] == current.as_bytes()[0]
                        && token.len() >= current.len()
                        && line.trim() == token =>
                {
                    open = None
                }

                Some(_) => {}
            }

            continue;
        }

        if open.is_none()
            && let Some(title) = heading.captures(line)
        {
            found.push((index, title[1].to_string()));
        }
    }

    if open.is_some() {
        return Err("unclosed Markdown fence".to_string());
    }

    Ok(found)
}

fn strings(row: &Json, field: &str, id: &str) -> Result<Option<Vec<String>>> {
    let value = row.get(field);

    if matches!(value, Json::Null) {
        return Ok(None);
    }

    let items: Option<Vec<String>> = value
        .items()
        .iter()
        .map(|v| v.as_str().map(String::from))
        .collect();
    let unique = items
        .as_ref()
        .is_some_and(|list| list.iter().collect::<HashSet<_>>().len() == list.len());

    match items {
        Some(list) if matches!(value, Json::Arr(_)) && unique => Ok(Some(list)),
        _ => Err(format!("invalid {field}: {id}")),
    }
}

fn reject_duplicate_keys(json: &Json) -> Result<()> {
    match json {
        Json::Obj(fields) => {
            let mut seen = HashSet::new();

            for (key, value) in fields {
                if !seen.insert(key) {
                    return Err(format!("duplicate JSON key: {key}"));
                }

                reject_duplicate_keys(value)?;
            }

            Ok(())
        }
        Json::Arr(items) => items.iter().try_for_each(reject_duplicate_keys),
        _ => Ok(()),
    }
}

pub fn parse_unique(text: &str) -> Result<Json> {
    let json = Json::parse(text)?;

    reject_duplicate_keys(&json)?;

    Ok(json)
}

fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();

    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
}

fn section(
    lines: &[&str],
    found: &[(usize, String)],
    heading: Option<&str>,
    id: &str,
) -> Result<(usize, usize)> {
    let Some(heading) = heading else {
        return Ok((0, lines.len()));
    };

    let hits: Vec<usize> = found
        .iter()
        .enumerate()
        .filter(|(_, (_, name))| name == heading)
        .map(|(n, _)| n)
        .collect();

    let [n] = hits[..] else {
        return Err(format!("{id}: heading missing or ambiguous: {heading}"));
    };

    Ok((
        found[n].0,
        found.get(n + 1).map_or(lines.len(), |next| next.0),
    ))
}

pub fn body_of(lines: &[&str], start: usize, end: usize) -> String {
    format!("{}\n", lines[start..end].join("\n").trim_end())
}

pub fn read_lines(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn load_entry(
    root: &Path,
    id: &str,
    row: &Json,
    cache: &mut HashMap<String, String>,
) -> Result<Entry> {
    if !valid_id(id) || !matches!(row, Json::Obj(_)) {
        return Err(format!("invalid contract: {id}"));
    }

    if row
        .fields()
        .iter()
        .any(|(key, _)| !ALLOWED_KEYS.contains(&key.as_str()))
    {
        return Err(format!("unknown metadata: {id}"));
    }

    let (Some(kind), Some(file)) = (row.get("kind").as_str(), row.get("file").as_str()) else {
        return Err(format!("{id}: kind and file are required"));
    };

    let docs = root
        .join("docs")
        .canonicalize()
        .map_err(|e| format!("docs: {e}"))?;
    let path = root
        .join(file)
        .canonicalize()
        .map_err(|e| format!("{file}: {e}"))?;

    if !path.starts_with(&docs) || path.extension().is_none_or(|e| e != "md") {
        return Err(format!("unsafe source: {file}"));
    }

    if !KINDS.contains(&kind) || kind == "layout" || kind == "journey" {
        return Err(format!("invalid contract kind: {id}"));
    }

    let mut meta = BTreeMap::new();
    let mut lists = Vec::new();

    for field in ["requires", "related", "aliases"] {
        let values = strings(row, field, id)?;

        if let Some(list) = &values {
            meta.insert(field.to_string(), list.clone());
        }

        lists.push(values.unwrap_or_default());
    }

    let heading = match row.get("heading") {
        Json::Null => None,
        Json::Str(text) => Some(text.clone()),
        _ => return Err(format!("{id}: heading missing or ambiguous")),
    };

    let text = match cache.get(file) {
        Some(text) => text.clone(),
        None => {
            let text = read_lines(&path)?;

            cache.insert(file.to_string(), text.clone());
            text
        }
    };

    let lines: Vec<&str> = text.lines().collect();
    let (start, end) = section(&lines, &headings(&lines)?, heading.as_deref(), id)?;
    let aliases = lists.pop().unwrap_or_default();
    let related = lists.pop().unwrap_or_default();
    let requires = lists.pop().unwrap_or_default();

    Ok(Entry {
        kind: kind.to_string(),
        file: file.to_string(),
        heading,
        requires,
        related,
        aliases,
        meta,
        start: start + 1,
        end,
        body: body_of(&lines, start, end),
    })
}

/// Required contracts first, each once, dependencies before dependents.
pub fn closure(index: &Index, ids: &[String]) -> Result<Vec<String>> {
    fn visit(
        index: &Index,
        id: &str,
        active: &mut HashSet<String>,
        done: &mut HashSet<String>,
        ordered: &mut Vec<String>,
    ) -> Result<()> {
        let Some(entry) = index.map.get(id) else {
            return Err(format!("unknown contract: {id}; use list/search"));
        };

        if active.contains(id) {
            return Err(format!("required dependency cycle at {id}"));
        }

        if done.contains(id) {
            return Ok(());
        }

        active.insert(id.to_string());

        for dependency in &entry.requires {
            visit(index, dependency, active, done, ordered)?;
        }

        active.remove(id);
        done.insert(id.to_string());
        ordered.push(id.to_string());

        Ok(())
    }

    let (mut active, mut done, mut ordered) = (HashSet::new(), HashSet::new(), Vec::new());

    for id in ids {
        visit(index, id, &mut active, &mut done, &mut ordered)?;
    }

    Ok(ordered)
}

pub fn read_index(root: &Path) -> Result<Index> {
    let raw = parse_unique(&read_lines(&root.join("docs/context-index.json"))?)?;
    let contracts = raw.get("contracts");

    if raw.get("version").as_f64() != Some(1.0) || !matches!(contracts, Json::Obj(_)) {
        return Err("unsupported context index".to_string());
    }

    let mut index = Index::default();
    let mut cache = HashMap::new();

    for (id, row) in contracts.fields() {
        index.insert(id.clone(), load_entry(root, id, row, &mut cache)?);
    }

    derive_entries(root, &mut index)?;

    for (id, entry) in index.iter() {
        for dependency in entry.requires.iter().chain(&entry.related) {
            if !index.map.contains_key(dependency) || dependency == id {
                return Err(format!("{id}: invalid dependency {dependency}"));
            }
        }
    }

    closure(&index, &index.order)?;

    Ok(index)
}
