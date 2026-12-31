//! Limit guide length while keeping the audit register and tool inputs intact.

use crate::common::{Result, finish, git, repo};
use std::io;
use std::process::ExitCode;

const LIMIT: usize = 400;
const GUIDE: &str = "docs/development/documentation.md";
const WORD_LIMIT_EXEMPTIONS: &[&str] = &[
    "docs/reference/source-map.md",
    "docs/reference/trace.md",
    "docs/reference/profiler-rules.md",
];

fn contains_ascii_ci(haystack: &str, needle: &[u8]) -> bool {
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

fn is_roadmap(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("docs/") else {
        return false;
    };

    let mut parts = rest.rsplit('/');
    let file = parts.next().unwrap_or(rest);
    parts.any(|dir| dir.eq_ignore_ascii_case("roadmaps")) || contains_ascii_ci(file, b"roadmap")
}

fn applies(path: &str) -> bool {
    (path == "README.md" || (path.starts_with("docs/") && path.ends_with(".md")))
        && !WORD_LIMIT_EXEMPTIONS.contains(&path)
        && !is_roadmap(path)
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
                "{path}: {words} words (limit {LIMIT}); cut {} words; cut text or link to details; \
                 do not cram text or split pages solely to evade the cap; see {GUIDE}",
                words - LIMIT
            )),
            Err(error) => problems.push(format!(
                "{path}: cannot read Markdown for the {LIMIT}-word limit: {error}; see {GUIDE}",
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
            rows.push((LIMIT.saturating_sub(words), words, path));
        }
    }

    rows.sort_unstable();
    Ok(rows
        .into_iter()
        .map(|(left, words, path)| {
            let over = words.saturating_sub(LIMIT);
            let note = if over > 0 {
                format!("{over} OVER")
            } else {
                format!("{left} left")
            };
            format!("{path} {words}/{LIMIT} ({note})")
        })
        .collect())
}

/// `doc-budget [paths]`: print remaining words per capped page, fewest left first.
pub fn budget(args: &[String]) -> ExitCode {
    finish(budget_lines(args).map(|lines| lines.iter().for_each(|line| println!("{line}"))))
}

#[cfg(test)]
mod tests {
    use super::applies;

    #[test]
    fn roadmaps_are_exempt_while_normal_docs_stay_capped() {
        let doc = |rel: &str| format!("docs/{rel}");

        assert!(!applies("docs/roadmap.md"));
        assert!(!applies(&doc("Roadmap.md")));
        assert!(!applies(&doc("development/refactor-roadmap.md")));
        assert!(!applies(&doc("roadmaps/q1.md")));
        assert!(!applies(&doc("roadmaps/nested/plan.md")));
        assert!(!applies(&doc("development/roadmaps/q1.md")));
        assert!(!applies(&doc("development/roadmaps/nested/plan.md")));
        assert!(applies(&doc("development/my-roadmaps/q1.md")));
        assert!(applies(&doc("usage/foo.md")));
        assert!(applies("docs/development/documentation.md"));
        assert!(applies("README.md"));
    }
}
