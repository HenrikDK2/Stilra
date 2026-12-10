//! Keep the performance rules short and require a branch update for measured changes.
//!
//! A commit records a measurement when its message contains a before -> after pair with a unit,
//! for example "9.95 -> 1.85 ms" or "PSS 29 MiB -> 0.8 MiB". The branch (commits since it left
//! main) passes when one of its commits changes the Performance section of
//! docs/performance/performance.md, or when a commit carries the trailer
//! "Perf-doc: <why the finding is not generic>".

use crate::common::rx::re;
use crate::common::{Result, finish, git, repo};
use std::process::ExitCode;

const PERFORMANCE_DOC: &str = "docs/performance/performance.md";
const MAX_WORDS: usize = 900;
const MAX_BULLET_CHARS: usize = 300;
const EVIDENCE_DESTINATION: &str =
    "Put numbers in the commit message or docs/performance/benchmarks.";

macro_rules! unit {
    () => {
        r"(?:ns|µs|us|ms|s|B|KiB|MiB|GiB|KB|MB|GB|%|fps|Hz|wakeups?/s)"
    };
}

macro_rules! number {
    () => {
        r"\d[\d.,]*"
    };
}

/// A measurement: a number, optionally its unit, an arrow, a number, and a unit on at least
/// one side. The unit after the second number must not run into a letter.
pub fn measurement(text: &str) -> bool {
    let unit_first = re(concat!(
        number!(),
        r"\s*",
        unit!(),
        r"\s*(?:->|→)\s*",
        number!()
    ));
    let unit_last = re(concat!(
        number!(),
        r"\s*(?:->|→)\s*",
        number!(),
        r"\s*",
        unit!()
    ));

    if unit_first.is_match(text) {
        return true;
    }

    let mut at = 0;

    while let Some(hit) = unit_last.find_at(text, at) {
        if !text[hit.end()..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            return true;
        }

        at = hit.start() + text[hit.start()..].chars().next().map_or(1, char::len_utf8);
    }

    false
}

/// The Performance section, including its subheadings: after the `# Performance` line up to
/// the next heading of level 1 or 2.
fn performance_rules(markdown: &str) -> String {
    let lines: Vec<&str> = markdown.split_inclusive('\n').collect();
    let Some(start) = lines.iter().position(|line| *line == "# Performance\n") else {
        return String::new();
    };

    let body: String = lines[start + 1..]
        .iter()
        .take_while(|line| !(line.starts_with("# ") || line.starts_with("## ")))
        .copied()
        .collect();

    body.trim().to_string()
}

fn doc_errors(doc: &str) -> Vec<String> {
    let separator = re(r"^\s*\|?\s*:?-+:?\s*(?:\|\s*:?-+:?\s*)*\|?\s*$");
    let evidence = re(concat!(
        r"[+−-]?\d[\d.,]*(?:/[+−-]?\d[\d.,]*)*(?:\s*",
        unit!(),
        r")?\s*(?:->|→)\s*[+−-]?\d[\d.,]*(?:/[+−-]?\d[\d.,]*)*(?:\s*",
        unit!(),
        ")?"
    ));
    let bullet = re(r"^\s*(?:[-+*]|\d+[.)])\s+");
    let link = re(r"\]\([^)]*\)");
    let specific = re(r"\b[\w-]+\.(?:rs|py|toml|md)\b|::|\b(?:src|libs|crates|scripts)/");
    let mut errors = Vec::new();
    let words = doc.split_whitespace().count();

    if words > MAX_WORDS {
        errors.push(format!(
            "{words} words exceeds {MAX_WORDS}. Merge or trim rules. {EVIDENCE_DESTINATION}"
        ));
    }

    for (index, line) in doc.lines().enumerate() {
        let number = index + 1;

        if line.contains('|') && separator.is_match(line) {
            errors.push(format!(
                "line {number} starts a table. Remove the table. {EVIDENCE_DESTINATION}"
            ));
        }

        if evidence.is_match(line) {
            errors.push(format!(
                "line {number} has before/after numbers. {EVIDENCE_DESTINATION}"
            ));
        }

        if bullet.is_match(line) {
            if line.chars().count() > MAX_BULLET_CHARS {
                errors.push(format!(
                    "line {number} exceeds {MAX_BULLET_CHARS} characters. Shorten the bullet. \
                     {EVIDENCE_DESTINATION}"
                ));
            }

            if specific.is_match(&link.replace_all(line, "]")) {
                errors.push(format!(
                    "line {number} names files or functions. Use component-neutral rules."
                ));
            }
        }
    }

    errors
}

/// (sha, message) for commits on HEAD that main does not have.
fn branch_commits() -> Vec<(String, String)> {
    let Ok(base) = git::output(&["merge-base", "HEAD", "main"]) else {
        return Vec::new();
    };

    let range = format!("{base}..HEAD");
    let Ok(log) = git::output(&["log", "--no-merges", "--format=%H%x00%B%x01", &range]) else {
        return Vec::new();
    };

    log.split('\x01')
        .filter(|record| !record.trim().is_empty())
        .filter_map(|record| record.trim_matches('\n').split_once('\0'))
        .map(|(sha, message)| (sha.to_string(), message.to_string()))
        .collect()
}

fn touches_performance_doc(sha: &str) -> bool {
    let parent = format!("{sha}^");
    let status = git::output(&[
        "diff",
        "--no-renames",
        "--name-status",
        &parent,
        sha,
        "--",
        PERFORMANCE_DOC,
    ])
    .unwrap_or_default();

    if status.is_empty() || status.starts_with('D') {
        return false;
    }

    let after = performance_rules(
        &git::output(&["show", &format!("{sha}:{PERFORMANCE_DOC}")]).unwrap_or_default(),
    );

    let before = if status.starts_with('A') {
        String::new()
    } else {
        performance_rules(
            &git::output(&["show", &format!("{parent}:{PERFORMANCE_DOC}")]).unwrap_or_default(),
        )
    };

    !after.is_empty() && after != before
}

pub fn check() -> Result<()> {
    let source = std::fs::read_to_string(repo::root().join(PERFORMANCE_DOC))
        .map_err(|e| format!("{PERFORMANCE_DOC}: {e}"))?;
    let rules = performance_rules(&source);

    let errors = if rules.is_empty() {
        vec!["Restore the Performance section.".to_string()]
    } else {
        doc_errors(&rules)
    };

    if !errors.is_empty() {
        return Err(errors
            .iter()
            .map(|e| format!("perf doc: {PERFORMANCE_DOC}: {e}"))
            .collect::<Vec<_>>()
            .join("\n"));
    }

    let commits = branch_commits();
    let measured: Vec<&str> = commits
        .iter()
        .filter(|(_, m)| measurement(m))
        .map(|(sha, _)| sha.as_str())
        .collect();
    let exempt = re(r"(?m)^Perf-doc:\s*\S");

    if measured.is_empty()
        || commits.iter().any(|(_, m)| exempt.is_match(m))
        || commits.iter().any(|(sha, _)| touches_performance_doc(sha))
    {
        return Ok(());
    }

    let short: Vec<&str> = measured
        .iter()
        .map(|sha| &sha[..7.min(sha.len())])
        .collect();

    Err(format!(
        concat!(
            "perf doc: commits {} record a measured change, but no branch commit updates the ",
            "Performance section of {}. Add a generic rule there or the trailer ",
            "'Perf-doc: <why it is not generic>' to a commit."
        ),
        short.join(", "),
        PERFORMANCE_DOC
    ))
}

pub fn run(_args: &[String]) -> ExitCode {
    finish(check())
}

#[cfg(test)]
mod tests {
    use super::{measurement, performance_rules};

    #[test]
    fn measurement_needs_an_arrow_and_a_unit_that_ends_cleanly() {
        assert!(measurement("frame 9.95 -> 1.85 ms"));
        assert!(measurement("PSS 29 MiB -> 0.8 MiB"));
        assert!(measurement("9 → 3 ms"));
        assert!(!measurement("9 -> 3 msx"));
        assert!(!measurement("3 -> 4 items"));
    }

    #[test]
    fn section_ends_at_the_next_top_level_heading() {
        let doc = "# Title\n# Performance\nrule\n### sub\nmore\n## Next\nout\n";

        assert_eq!(performance_rules(doc), "rule\n### sub\nmore");
        assert_eq!(performance_rules("no section\n"), "");
    }
}
