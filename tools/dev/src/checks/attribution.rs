//! Reject co-author and tool attribution in branch commits and tracked files (owner rule).
//!
//! Commits are checked from where HEAD left main. The commit-msg hook in
//! scripts/hooks/strip-attribution strips these lines automatically; this check catches commits
//! made without the hook.

use crate::common::{Result, finish, git, process};
use std::process::ExitCode;

// Both patterns are assembled so this file does not match itself.
const CO_AUTHOR: &str = concat!("co-authored", "-by:");
const FILE_PATTERN: &str = concat!("co-authored", "-by:|generated with \\[?claude code");

/// Files that must name the pattern in order to enforce it.
const ALLOWED_FILES: &[&str] = &[
    "scripts/hooks/commit-msg",
    "scripts/hooks/strip-attribution",
];

fn carries_attribution(message: &str) -> bool {
    let lower = message.to_lowercase();

    lower
        .lines()
        .any(|line| line.trim_start().starts_with(CO_AUTHOR))
        || lower.contains(concat!("generated with ", "claude code"))
        || lower.contains(concat!("generated with ", "[claude code"))
}

fn offending_commits() -> Result<Vec<String>> {
    let Ok(base) = git::output(&["merge-base", "HEAD", "main"]) else {
        return Ok(Vec::new());
    };

    if base.is_empty() {
        return Ok(Vec::new());
    }

    let range = format!("{base}..HEAD");
    let log = git::output(&["log", "--format=%h%x00%B%x01", &range])?;
    let mut found = Vec::new();

    for record in log.split('\x01') {
        if let Some((sha, message)) = record.trim_matches('\n').split_once('\0')
            && carries_attribution(message)
        {
            found.push(sha.to_string());
        }
    }

    Ok(found)
}

fn offending_files() -> Result<Vec<String>> {
    let tracked = process::stdout("git", &["ls-files", "-z", "--cached"])?;
    let mut names: Vec<String> = tracked
        .split(|b| *b == 0)
        .filter(|n| !n.is_empty())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .filter(|n| !ALLOWED_FILES.contains(&n.as_str()))
        .filter(|n| std::fs::symlink_metadata(n).is_ok_and(|m| m.is_file()))
        .collect();
    names.sort();
    let mut args = vec![
        "--literal-pathspecs",
        "grep",
        "-lz",
        "-i",
        "-E",
        FILE_PATTERN,
        "--",
    ];
    args.extend(names.iter().map(String::as_str));
    let output = process::capture("git", &args)?;

    if !matches!(output.status.code(), Some(0 | 1)) {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }

    Ok(output
        .stdout
        .split(|b| *b == 0)
        .filter(|n| !n.is_empty())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .collect())
}

pub fn check() -> Result<()> {
    let (commits, files) = (offending_commits()?, offending_files()?);
    let mut messages = Vec::new();

    if !commits.is_empty() {
        messages.push(format!(
            "attribution: commits {} carry Co-Authored-By or tool attribution. Remove it: git \
             filter-branch -f --msg-filter \"$PWD/scripts/hooks/strip-attribution\" main..HEAD (or \
             reword), and install the hook: cp scripts/hooks/commit-msg \
             $(git rev-parse --git-common-dir)/hooks/",
            commits.join(", ")
        ));
    }

    if !files.is_empty() {
        messages.push(format!(
            "attribution: remove Co-Authored-By or tool attribution from {}",
            files.join(", ")
        ));
    }

    if messages.is_empty() {
        Ok(())
    } else {
        Err(messages.join("\n"))
    }
}

pub fn run(_args: &[String]) -> ExitCode {
    finish(check())
}

#[cfg(test)]
mod tests {
    use super::carries_attribution;

    #[test]
    fn trailer_and_tool_line_are_found_anywhere_in_a_message() {
        assert!(carries_attribution(&format!(
            "subject\n\nbody\n  Co-Authored{}: A <a@b>",
            "-By"
        )));
        assert!(carries_attribution(&format!(
            "x\n\nGenerated {} [Claude Code](https://x)",
            "with"
        )));
        assert!(!carries_attribution(
            "subject\n\nmentions co-authors in prose"
        ));
    }
}
