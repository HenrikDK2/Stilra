//! Bound overview length while preserving exact data files consumed by tools.

use crate::common::repo;
use std::io;

const LIMIT: usize = 350;
const GUIDE: &str = "docs/development/documentation.md";
const DATA_FILES: &[&str] = &[
    "docs/reference/source-map.md",
    "docs/reference/trace.md",
    "docs/reference/profiler-rules.md",
    "docs/reference/benchmark-weights.md",
];

fn applies(path: &str) -> bool {
    (path == "README.md" || (path.starts_with("docs/") && path.ends_with(".md")))
        && !DATA_FILES.contains(&path)
}

fn word_count(path: &str) -> io::Result<Option<usize>> {
    let full = repo::root().join(path);

    match std::fs::symlink_metadata(&full) {
        Ok(metadata) if metadata.is_file() || metadata.file_type().is_symlink() => {
            std::fs::read_to_string(full).map(|text| Some(text.split_whitespace().count()))
        }
        // Git's working-file list also contains deleted or replaced index entries.
        Ok(_) => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn problems(files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();

    for path in files.iter().filter(|path| applies(path)) {
        match word_count(path) {
            Ok(Some(words)) if words > LIMIT => problems.push(format!(
                "{path}: {words} words (limit {LIMIT}); cut text or link to details; \
                 do not cram text or split pages solely to evade the cap; see {GUIDE}"
            )),
            Err(error) => problems.push(format!(
                "{path}: cannot read Markdown for the {LIMIT}-word limit: {error}; see {GUIDE}"
            )),
            _ => {}
        }
    }

    problems
}
