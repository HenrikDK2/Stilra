//! Disk cache of the per-file facts behind the ctx index, `.target/ctx/facts.bin`.
//!
//! A file's facts are reused when its path, modification time and size are unchanged and the
//! cache was written by the same `stilra-dev` binary (a parser change invalidates everything).
//! Postings are always derived from the facts, so edits and new files are seen immediately.
//! Format: little-endian integers; strings and lists carry a `u32` length.

use super::ctx_parse::Fact;
use super::ctx_terms::Terms;
use super::ctx_walk::Item;
use std::collections::HashMap;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// Entries are written in this many blocks, decoded on separate threads.
const BLOCKS: usize = 8;
const MAGIC: &[u8] = b"ctx-facts 3\n";

/// Modification time (ns) and size of a file.
pub type Stamp = (u64, u64);

pub fn stamp_of(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    let nanos = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();

    Some((u64::try_from(nanos).ok()?, meta.len()))
}

/// Identity of the cache layout and the parser behind it: facts written under another schema
/// are not trusted. A tools edit keeps the cache; bump this `MAGIC` and `ctx_snap::MAGIC` together
/// with any change to parsing, terms or the layouts.
fn build_id() -> Vec<u8> {
    MAGIC.to_vec()
}

fn number(out: &mut Vec<u8>, value: usize) {
    out.extend(u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes());
}

fn text(out: &mut Vec<u8>, value: &str) {
    number(out, value.len());
    out.extend(value.as_bytes());
}

fn terms(out: &mut Vec<u8>, value: &Terms) {
    number(out, value.len());

    for (term, weight) in value {
        text(out, term);
        out.extend(weight.to_le_bytes());
    }
}

pub fn encode_items(out: &mut Vec<u8>, values: &[Item]) {
    number(out, values.len());
    values.iter().for_each(|value| item(out, value));
}

pub fn decode_items(bytes: &[u8]) -> Option<Vec<Item>> {
    Reader { bytes }.list(Reader::item)
}

fn item(out: &mut Vec<u8>, value: &Item) {
    for part in [
        &value.kind,
        &value.name,
        &value.parent,
        &value.sig,
        &value.doc,
    ] {
        text(out, part);
    }

    for count in [value.line, value.start, value.end] {
        number(out, count);
    }

    out.push(u8::from(value.test));
}

/// The cache bytes for (path, stamp, facts) entries.
pub fn dump(entries: &[(String, Stamp, &Fact)]) -> Vec<u8> {
    let mut out = build_id();
    let size = entries.len().div_ceil(BLOCKS).max(1);

    number(&mut out, entries.chunks(size).count());

    for chunk in entries.chunks(size) {
        let block = block(chunk);

        number(&mut out, block.len());
        out.extend(block);
    }

    out
}

/// One independently decodable run of entries.
fn block(entries: &[(String, Stamp, &Fact)]) -> Vec<u8> {
    let mut out = Vec::new();

    number(&mut out, entries.len());

    for (path, (time, size), fact) in entries {
        text(&mut out, path);
        out.extend(time.to_le_bytes());
        out.extend(size.to_le_bytes());
        number(&mut out, fact.lines);

        match &fact.pkg {
            Some((name, deps)) => {
                out.push(1);
                text(&mut out, name);
                number(&mut out, deps.len());
                deps.iter().for_each(|dep| text(&mut out, dep));
            }
            None => out.push(0),
        }

        number(&mut out, fact.items.len());
        fact.items.iter().for_each(|value| item(&mut out, value));
        number(&mut out, fact.ids.len());
        fact.ids.iter().for_each(|id| text(&mut out, id));
        terms(&mut out, &fact.terms);
        number(&mut out, fact.sterms.len());
        fact.sterms.iter().for_each(|value| terms(&mut out, value));
    }

    out
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.bytes.split_at_checked(count)?;
        self.bytes = rest;

        Some(head)
    }

    fn word(&mut self) -> Option<[u8; 4]> {
        self.take(4)?.try_into().ok()
    }

    fn wide(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn number(&mut self) -> Option<usize> {
        usize::try_from(u32::from_le_bytes(self.word()?)).ok()
    }

    fn text(&mut self) -> Option<String> {
        let length = self.number()?;

        Some(String::from_utf8_lossy(self.take(length)?).into_owned())
    }

    fn terms(&mut self) -> Option<Terms> {
        let count = self.number()?;

        (0..count)
            .map(|_| Some((self.text()?, f32::from_le_bytes(self.word()?))))
            .collect()
    }

    fn item(&mut self) -> Option<Item> {
        let (kind, name, parent) = (self.text()?, self.text()?, self.text()?);
        let (sig, doc) = (self.text()?, self.text()?);
        let (line, start, end) = (self.number()?, self.number()?, self.number()?);

        Some(Item {
            kind,
            name,
            parent,
            line,
            start,
            end,
            sig,
            doc,
            test: self.take(1)? == [1],
        })
    }

    fn list<T>(&mut self, mut one: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let count = self.number()?;

        (0..count).map(|_| one(self)).collect()
    }

    fn entry(&mut self) -> Option<(String, (Stamp, Fact))> {
        let path = self.text()?;
        let stamp = (self.wide()?, self.wide()?);
        let lines = self.number()?;

        let pkg = match self.take(1)? {
            [1] => Some((self.text()?, self.list(Self::text)?)),
            _ => None,
        };

        let items = self.list(Self::item)?;
        let ids = self.list(Self::text)?;
        let (terms, sterms) = (self.terms()?, self.list(Self::terms)?);

        Some((
            path,
            (
                stamp,
                Fact {
                    lines,
                    items,
                    terms,
                    ids,
                    pkg,
                    sterms,
                },
            ),
        ))
    }
}

/// Cached facts by path; empty when the bytes are malformed or written by another build.
pub fn parse(bytes: &[u8]) -> HashMap<String, (Stamp, Fact)> {
    let id = build_id();
    let Some(body) = bytes.strip_prefix(id.as_slice()) else {
        return HashMap::new();
    };

    let mut reader = Reader { bytes: body };
    let Some(blocks) = reader.list(|r| {
        let length = r.number()?;

        r.take(length)
    }) else {
        return HashMap::new();
    };
    let decoded: Vec<Option<Vec<_>>> = std::thread::scope(|scope| {
        #[expect(
            clippy::needless_collect,
            reason = "perf-ok: every thread starts before the first join"
        )]
        let handles: Vec<_> = blocks
            .into_iter()
            .map(|bytes| scope.spawn(move || Reader { bytes }.list(Reader::entry)))
            .collect();

        handles
            .into_iter()
            .map(|h| h.join().ok().flatten())
            .collect()
    });

    decoded
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .map(|all| all.into_iter().flatten().collect())
        .unwrap_or_default()
}

pub fn load(root: &Path) -> HashMap<String, (Stamp, Fact)> {
    std::fs::read(root.join(".target/ctx/facts.bin")).map_or_else(|_| HashMap::new(), |b| parse(&b))
}

/// Write the cache atomically; a failure only costs the next call a re-parse.
pub fn store(root: &Path, entries: &[(String, Stamp, &Fact)]) {
    let dir = root.join(".target/ctx");
    let temp = dir.join(format!("facts.bin.{}", std::process::id()));

    if std::fs::create_dir_all(&dir).is_ok()
        && std::fs::write(&temp, dump(entries)).is_ok()
        && std::fs::rename(&temp, dir.join("facts.bin")).is_err()
    {
        let _ = std::fs::remove_file(&temp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::ctx_parse::facts;

    #[test]
    fn facts_round_trip_through_the_cache() {
        let text = "/// Walks the ledger.\npub fn walk_ledger() {}\n\nstruct Ledger;\n";
        let cargo = "[package]\nname = \"demo\"\n\n[dependencies]\nserde = \"1\"\n";
        let (rust, toml) = (facts("a/b/ledger.rs", text), facts("a/Cargo.toml", cargo));
        let entries = [
            ("a/b/ledger.rs".to_string(), (7, 9), &rust),
            ("a/Cargo.toml".to_string(), (1, 2), &toml),
        ];
        let mut found = parse(&dump(&entries));
        let (stamp, back) = found.remove("a/b/ledger.rs").expect("cached");

        assert_eq!(stamp, (7, 9));
        assert_eq!((back.lines, &back.items), (rust.lines, &rust.items));
        assert_eq!(
            (&back.terms, &back.ids, &back.sterms),
            (&rust.terms, &rust.ids, &rust.sterms)
        );
        assert_eq!(found["a/Cargo.toml"].1.pkg, toml.pkg);
    }

    #[test]
    fn truncated_or_foreign_bytes_are_ignored() {
        let rust = facts("x.rs", "fn one() {}\n");
        let mut bytes = dump(&[("x.rs".to_string(), (1, 1), &rust)]);

        assert_eq!(parse(&bytes).len(), 1);
        bytes.truncate(bytes.len() - 3);
        assert!(parse(&bytes).is_empty());
        assert!(parse(b"other").is_empty());
    }
}
