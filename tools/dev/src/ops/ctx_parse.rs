//! Per-file facts for the ctx index: items (symbols with spans), weighted terms, identifiers.
//!
//! Term weights are fielded (BM25F style): path sub-words, defined symbol names, docs, headings
//! and body words (identifiers, comments, strings) get different weights.

use super::ctx_pyfacts::python_facts;
use super::ctx_rust::{Kind, lex};
use super::ctx_terms::{Terms, add, split};
use super::ctx_walk::{Item, items};
use std::collections::{BTreeSet, HashMap};

const W_NAME: f32 = 3.0;
const W_PATH: f32 = 4.0;
/// Items beyond this many per file are not indexed.
pub const MAX_ITEMS: usize = (1 << 12) - 1;
const W_SYMBOL: f32 = 2.0;
pub const W_DOC: f32 = 1.0;
pub const W_BODY: f32 = 0.3;
const SOURCE_SUFFIXES: &[&str] = &[
    ".rs", ".py", ".md", ".toml", ".nix", ".sh", ".frag", ".vert", ".wgsl", ".comp",
];

pub struct Fact {
    pub lines: usize,
    pub items: Vec<Item>,
    pub terms: Terms,
    pub ids: Vec<String>,
    /// Cargo.toml only: package name and dependency names.
    pub pkg: Option<(String, Vec<String>)>,
    /// Symbol-field terms of each indexed item (the first `MAX_ITEMS`), parallel to `items`.
    pub sterms: Vec<Terms>,
}

/// Terms of one item for the symbol postings: name, parent and doc words.
pub fn symbol_terms(item: &Item) -> Terms {
    let mut terms = Terms::new();

    for (words, weight) in [
        (split(&item.name), W_NAME),
        (split(&item.parent), 1.0),
        (split(&item.doc), 1.0),
    ] {
        add(&mut terms, &words, weight);
    }

    terms
}

fn suffix_of(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);

    name.rfind('.').map_or("", |at| &name[at..])
}

/// Whether PATH (repo-relative) is source or docs worth indexing.
pub fn indexable(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);

    if name == "Cargo.lock" || name == "flake.lock" {
        return false;
    }

    let suffix = suffix_of(path);

    SOURCE_SUFFIXES.contains(&suffix)
        || name == ".justfile"
        || (suffix.is_empty() && path.starts_with("tools/scripts/"))
}

/// `[A-Za-z_][A-Za-z0-9_]{2,}` words of TEXT.
pub fn idents(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut start = None;

    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        let word = c.is_ascii_alphanumeric() || c == '_';

        match (start, word) {
            (None, true) => start = Some(at),
            (Some(from), false) => {
                let candidate = &text[from..at];

                if candidate.len() >= 3 && !candidate.as_bytes()[0].is_ascii_digit() {
                    found.push(candidate);
                }

                start = None;
            }
            _ => {}
        }
    }

    found
}

fn rust_facts(text: &str, terms: &mut Terms) -> (Vec<Item>, BTreeSet<String>) {
    let tokens = lex(text);
    let found = items(text, &tokens);
    let mut ids = BTreeSet::new();
    let mut counts: HashMap<&str, u16> = HashMap::new();

    for token in &tokens {
        match token.kind {
            Kind::Id => *counts.entry(token.value.as_str()).or_insert(0) += 1,
            Kind::Doc => add(terms, &split(&token.value), W_DOC),
            Kind::Cmt | Kind::Str => add(terms, &split(&token.value), W_BODY),
            _ => {}
        }
    }

    for (word, count) in counts {
        ids.insert(word.to_string());

        for part in split(word) {
            *terms.entry(part).or_insert(0.0) += W_BODY * f32::from(count);
        }
    }

    (found, ids)
}

/// `^(#{1,6})\s+(.*?)\s*#*\s*$` as (level, title).
fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.chars().take_while(|&c| c == '#').count();
    let rest = &line[level..];

    if !(1..=6).contains(&level) || !rest.starts_with(char::is_whitespace) {
        return None;
    }

    let title = rest
        .trim_start()
        .trim_end()
        .trim_end_matches('#')
        .trim_end();

    Some((level, title))
}

fn markdown_facts(text: &str, terms: &mut Terms) -> (Vec<Item>, BTreeSet<String>) {
    let mut found: Vec<Item> = Vec::new();
    let mut open: Vec<(usize, usize, String)> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();

    for (at, line) in lines.iter().enumerate() {
        let number = at + 1;

        let Some((level, title)) = heading(line) else {
            add(terms, &split(line), W_BODY);
            continue;
        };

        add(terms, &split(title), W_DOC * 2.0);

        while open
            .last()
            .is_some_and(|(open_level, _, _)| *open_level >= level)
        {
            if let Some((_, slot, _)) = open.pop() {
                found[slot].end = found[slot].line.max(number - 1);
            }
        }

        found.push(Item {
            kind: format!("h{level}"),
            name: title.to_string(),
            parent: open.last().map_or(String::new(), |(_, _, t)| t.clone()),
            line: number,
            start: number,
            end: lines.len(),
            sig: line.trim().chars().take(200).collect(),
            doc: String::new(),
            test: false,
        });
        open.push((level, found.len() - 1, title.to_string()));
    }

    (found, BTreeSet::new())
}

/// `^(?:function\s+)?([A-Za-z_][\w-]*)\s*\(\)\s*\{` as the function name.
fn shell_function(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("function").map_or(line, |r| {
        if r.starts_with(char::is_whitespace) {
            r.trim_start()
        } else {
            line
        }
    });
    let first = rest.chars().next()?;

    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }

    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-'))
        .unwrap_or(rest.len());
    let tail = rest[end..].trim_start().strip_prefix("()")?;

    tail.trim_start().starts_with('{').then_some(&rest[..end])
}

fn text_facts(text: &str, terms: &mut Terms) -> (Vec<Item>, BTreeSet<String>) {
    add(terms, &split(text), W_BODY);
    let found = text
        .lines()
        .enumerate()
        .filter_map(|(at, line)| {
            shell_function(line).map(|name| Item {
                kind: "sh".to_string(),
                name: name.to_string(),
                parent: String::new(),
                line: at + 1,
                start: at + 1,
                end: at + 1,
                sig: line.trim().chars().take(200).collect(),
                doc: String::new(),
                test: false,
            })
        })
        .collect();
    let ids = if text.len() < 200_000 {
        idents(text).into_iter().map(str::to_string).collect()
    } else {
        BTreeSet::new()
    };

    (found, ids)
}

/// Package name and dependency names of a Cargo.toml, read line by line (dotted keys such as
/// `version.workspace = true` are common here and not part of the shared TOML subset).
fn cargo_package(text: &str) -> Option<(String, Vec<String>)> {
    let (mut name, mut deps) = (None, BTreeSet::new());
    let mut section = String::new();

    for line in text.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[').and_then(|l| l.split_once(']')) {
            section = header.0.trim().to_string();

            if let Some(dep) = ["dependencies.", "build-dependencies.", "dev-dependencies."]
                .iter()
                .find_map(|p| section.strip_prefix(p))
            {
                deps.insert(dep.trim_matches('"').to_string());
            }

            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            continue;
        };

        let key = key.trim();

        if section == "package" && key == "name" {
            name = Some(value.trim().trim_matches('"').to_string());
        } else if ["dependencies", "build-dependencies", "dev-dependencies"]
            .contains(&section.as_str())
        {
            let dep = key.split('.').next().unwrap_or(key).trim_matches('"');

            if !dep.is_empty() {
                deps.insert(dep.to_string());
            }
        }
    }

    name.map(|n| (n, deps.into_iter().collect()))
}

/// Facts of one file: a pure function of the path and the content.
pub fn facts(path: &str, text: &str) -> Fact {
    let mut terms = Terms::new();
    add(&mut terms, &split(path), W_PATH);

    let (found, ids) = match suffix_of(path) {
        ".rs" => rust_facts(text, &mut terms),
        ".py" => python_facts(text, &mut terms),
        ".md" => markdown_facts(text, &mut terms),
        _ => text_facts(text, &mut terms),
    };

    for item in &found {
        add(&mut terms, &split(&item.name), W_SYMBOL);
    }

    let terms = terms
        .into_iter()
        .map(|(term, weight)| (term, (weight * 100.0).round() / 100.0))
        .collect();
    let newlines = text.matches('\n').count();

    let sterms = found.iter().take(MAX_ITEMS).map(symbol_terms).collect();

    Fact {
        sterms,
        lines: newlines + usize::from(!text.is_empty() && !text.ends_with('\n')),
        items: found,
        terms,
        ids: ids.into_iter().collect(),
        pkg: if path.ends_with("Cargo.toml") {
            cargo_package(text)
        } else {
            None
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexable_paths() {
        assert!(
            indexable("tools/scripts/dev/ctx") && indexable("a/b.rs") && indexable(".justfile")
        );
        assert!(!indexable("Cargo.lock") && !indexable("assets/logo.png"));
    }

    #[test]
    fn headings_and_shell_functions() {
        assert_eq!(heading("## Window state ##"), Some((2, "Window state")));
        assert_eq!(heading("####### too deep"), None);
        assert_eq!(shell_function("function build-it () {"), Some("build-it"));
        assert_eq!(shell_function("run() {"), Some("run"));
        assert_eq!(shell_function("echo hi"), None);
    }
}
