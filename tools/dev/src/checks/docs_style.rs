//! Bound overview length while preserving exact data files consumed by tools.

use crate::common::{Result, finish, git, repo};
use std::io;
use std::process::ExitCode;

const LIMIT: usize = 350;
const WORKFLOW_LIMIT: usize = 800;
const WORKFLOW_DIR: &str = "docs/agents/workflows/";
const OWNER_RULES: &str = "docs/agents/OWNER-RULES.md";
const OWNER_RULES_LIMIT: usize = 400;
const GUIDE: &str = "docs/development/documentation.md";
const DATA_FILES: &[&str] = &[
    "docs/reference/source-map.md",
    "docs/reference/trace.md",
    "docs/reference/profiler-rules.md",
];

fn applies(path: &str) -> bool {
    (path == "README.md" || (path.starts_with("docs/") && path.ends_with(".md")))
        && !DATA_FILES.contains(&path)
}

fn limit_for(path: &str) -> usize {
    if path.starts_with(WORKFLOW_DIR) {
        WORKFLOW_LIMIT
    } else if path == OWNER_RULES {
        OWNER_RULES_LIMIT
    } else {
        LIMIT
    }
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
            Ok(Some(words)) if words > limit_for(path) => problems.push(format!(
                "{path}: {words} words (limit {}); cut {} words; cut text or link to details; \
                 do not cram text or split pages solely to evade the cap; see {GUIDE}",
                limit_for(path),
                words - limit_for(path)
            )),
            Err(error) => problems.push(format!(
                "{path}: cannot read Markdown for the {}-word limit: {error}; see {GUIDE}",
                limit_for(path)
            )),
            _ => {}
        }
    }

    problems
}

fn budget_lines(paths: &[String]) -> Result<Vec<String>> {
    let files = if paths.is_empty() {
        git::working_files(&[])?
    } else {
        paths.to_vec()
    };
    let mut rows = Vec::new();

    for path in files.iter().filter(|path| applies(path)) {
        if let Some(words) = word_count(path).map_err(|error| format!("{path}: {error}"))? {
            rows.push((limit_for(path).saturating_sub(words), words, path));
        }
    }

    rows.sort_unstable();
    Ok(rows
        .into_iter()
        .map(|(left, words, path)| {
            let limit = limit_for(path);
            let over = words.saturating_sub(limit);
            let note = if over > 0 {
                format!("{over} OVER")
            } else {
                format!("{left} left")
            };
            format!("{path} {words}/{limit} ({note})")
        })
        .collect())
}

/// `doc-budget [paths]`: print remaining words per capped page, fewest left first.
pub fn budget(args: &[String]) -> ExitCode {
    finish(budget_lines(args).map(|lines| lines.iter().for_each(|line| println!("{line}"))))
}
