//! Span source map against the Rust sources and the trace contract.
//!
//! The profiler's crates are left out of the "emitted by a Rust source" scan: the span map holds
//! every name as a string literal, which would make the check vacuous.

use super::rust_text::has_fn;
use super::{read_lossy, root, verdict};
use crate::spanmap::{OPTIONAL, SPANS};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const CONTRACT: &str = "docs/reference/trace.md";
const PROFILER: [&str; 10] = [
    "packages/stilra-wm/profile",
    "packages/stilra-wm/profile-base",
    "packages/stilra-wm/profile-symbols",
    "packages/stilra-wm/profile-proc",
    "packages/stilra-wm/profile-memory",
    "packages/stilra-wm/profile-frames",
    "packages/stilra-wm/profile-gpu",
    "packages/stilra-wm/profile-stacks",
    "packages/stilra-wm/profile-trace",
    "packages/stilra-wm/profile-report-cli",
];

/// Every `*.rs` file below `directory`, skipping `excluded` (symlinked directories not followed).
fn walk(directory: &Path, excluded: &[PathBuf], found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };

        if kind.is_dir() && !excluded.contains(&path) && !path.ends_with("tests") {
            walk(&path, excluded, found);
        } else if kind.is_file() && path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// Text of the Rust sources under `packages` and `libs`, without the profiler's.
fn rust_sources(root: &Path) -> BTreeSet<String> {
    let mut paths = Vec::new();
    let excluded = PROFILER.map(|crate_| root.join(crate_));

    for base in ["packages", "libs"] {
        walk(&root.join(base), &excluded, &mut paths);
    }

    let mut names = BTreeSet::new();
    for path in paths {
        if path
            .file_stem()
            .is_some_and(|stem| stem.to_string_lossy().ends_with("tests"))
        {
            continue;
        }

        super::emitter::collect(&fs::read_to_string(path).unwrap(), false, &mut names);
    }
    names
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
        if !sources.contains(*name) {
            errors.push(format!(
                "span map: `{name}` is not emitted by any Rust source"
            ));
        }

        errors.extend(entry_errors(&root, name, entries));
    }

    let mapped: BTreeSet<String> = SPANS.iter().map(|row| row.0.to_owned()).collect();

    for name in mapped.difference(&documented) {
        errors.push(format!("trace.md Span source map lacks `{name}`"));
    }

    for name in documented.difference(&mapped) {
        errors.push(format!(
            "trace.md Span source map lists `{name}` missing from src/spanmap"
        ));
    }

    for (name, _) in OPTIONAL {
        if !mapped.contains(*name) {
            errors.push(format!("missing optional emitter {name}"));
        }
    }

    verdict("span map", &errors);
}
