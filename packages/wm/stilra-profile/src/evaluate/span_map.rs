//! Span source map against the Rust sources and the trace contract (`check_map` of
//! `scripts/profile/evaluate.py`).
//!
//! This crate is left out of the "emitted by a Rust source" scan: its own span map holds every
//! name as a string literal, which would make the check vacuous (the Python scan covered only
//! Rust while the table lived in Python).

use super::rust_text::has_fn;
use super::{read_lossy, root, verdict};
use crate::spanmap::{OPTIONAL, SPANS};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const CONTRACT: &str = "docs/architecture/trace-contract.md";
const SELF_CRATE: &str = "packages/wm/stilra-profile";

/// Every `*.rs` file below `directory`, skipping `excluded` (symlinked directories not followed).
fn walk(directory: &Path, excluded: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };

        if kind.is_dir() && path != excluded {
            walk(&path, excluded, found);
        } else if kind.is_file() && path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// Text of the Rust sources under `packages` and `libs`, without this crate.
fn rust_sources(root: &Path) -> Vec<String> {
    let mut paths = Vec::new();
    let excluded = root.join(SELF_CRATE);

    for base in ["packages", "libs"] {
        walk(&root.join(base), &excluded, &mut paths);
    }

    paths.iter().map(|path| read_lossy(path)).collect()
}

/// Names of the `| \`name\` |` rows after the contract's `# Span source map` heading.
fn documented(text: &str) -> BTreeSet<String> {
    let section = text
        .split_once("# Span source map")
        .map_or("", |(_, rest)| rest);

    section
        .split('\n')
        .filter_map(|line| {
            let rest = line.strip_prefix("| `")?;
            let (name, tail) = rest.split_once('`')?;

            (!name.is_empty() && tail.starts_with(" |")).then(|| name.to_owned())
        })
        .collect()
}

fn emitted(sources: &[String], name: &str) -> bool {
    let quoted = format!("\"{name}\"");

    sources.iter().any(|body| body.contains(&quoted))
}

/// The entry `file::function` of `name` exists.
fn entry_errors(root: &Path, name: &str, entries: &[(&str, &str)]) -> Vec<String> {
    let mut errors = Vec::new();

    for (path, function) in entries {
        let file = root.join(path);

        if !file.exists() {
            errors.push(format!("span map: `{name}` entry file {path} is missing"));
        } else if !has_fn(&read_lossy(&file), function) {
            errors.push(format!(
                "span map: `{name}` entry {path}::{function} does not exist"
            ));
        }
    }

    errors
}

#[test]
fn span_map() {
    let root = root();
    let sources = rust_sources(&root);
    let documented = documented(&read_lossy(&root.join(CONTRACT)));
    let mut errors = Vec::new();

    for (name, _, _, entries) in SPANS {
        if !emitted(&sources, name) {
            errors.push(format!(
                "span map: `{name}` is not emitted by any Rust source"
            ));
        }

        errors.extend(entry_errors(&root, name, entries));
    }

    let mapped: BTreeSet<String> = SPANS.iter().map(|row| row.0.to_owned()).collect();

    for name in mapped.difference(&documented) {
        errors.push(format!("trace-contract.md Span source map lacks `{name}`"));
    }

    for name in documented.difference(&mapped) {
        errors.push(format!(
            "trace-contract.md Span source map lists `{name}` missing from src/spanmap"
        ));
    }

    for (name, _) in OPTIONAL {
        if emitted(&sources, name) {
            println!(
                "note: `{name}` is now emitted; move it from OPTIONAL to SPANS and document it"
            );
        }
    }

    verdict("span map", &errors);
}
