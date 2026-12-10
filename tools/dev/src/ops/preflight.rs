//! Pre-flight for a worker branch before the gate, and the squash message built from its commits.

use super::lead_git::{self, at, raw};
use crate::common::{Result, repo};
use regex_lite::Regex;
use std::path::Path;

const PERF: &str = "docs/performance/performance.md";
const UNIT: &str = r"(?:ns|µs|us|ms|s|B|KiB|MiB|GiB|KB|MB|GB|%|fps|Hz|wakeups?/s)";
const NUMBER: &str = r"\d[\d.,]*";

fn trailer() -> Regex {
    Regex::new(concat!(
        r"(?im)^(?:co-authored-by|claude-session|generated with)\b.*\n?",
        r"|^https://claude\.ai/code/\S*\n?"
    ))
    .expect("trailer pattern")
}

fn strip(text: &str) -> String {
    trailer().replace_all(text, "").trim().to_string()
}

fn perf_lines(text: &str) -> Vec<String> {
    let found = Regex::new(r"(?m)^Perf-doc:.*$").expect("perf pattern");

    found
        .find_iter(text)
        .map(|hit| hit.as_str().to_string())
        .collect()
}

/// Newest non-merge commit message, older commit subjects, and any Perf-doc trailers.
pub fn squash_message(branch: &str, current: &str) -> Result<String> {
    squash_message_in(repo::root(), branch, current)
}

fn squash_message_in(dir: &Path, branch: &str, current: &str) -> Result<String> {
    let range = format!("origin/{current}..origin/{branch}");
    let log = at(dir, &["log", "--no-merges", "--format=%B%x01", &range])?;
    let commits: Vec<String> = log
        .split('\u{1}')
        .filter(|raw| !raw.trim().is_empty())
        .map(strip)
        .collect();

    let Some(first) = commits.first() else {
        let tip = at(
            dir,
            &["log", "-1", "--format=%B", &format!("origin/{branch}")],
        )?;

        return Ok(strip(&tip) + "\n");
    };

    let older: Vec<&str> = commits[1..]
        .iter()
        .filter(|c| !c.trim().is_empty())
        .filter_map(|c| c.lines().next())
        .collect();
    let mut text = first.clone();

    if !older.is_empty() {
        text += "\n\nCommits:\n";
        text += &older
            .iter()
            .map(|subject| format!("- {subject}"))
            .collect::<Vec<_>>()
            .join("\n");
    }

    let kept = perf_lines(&text);
    let mut extra: Vec<String> = Vec::new();

    for line in commits[1..].iter().flat_map(|c| perf_lines(c)) {
        if !kept.contains(&line) && !extra.contains(&line) {
            extra.push(line);
        }
    }

    if !extra.is_empty() {
        text += &format!("\n\n{}", extra.join("\n"));
    }

    Ok(text + "\n")
}

/// Files that conflict when `branch` merges into `current`, or empty (merge-tree, no checkout).
pub fn conflicts(branch: &str, current: &str) -> Vec<String> {
    let refs = [format!("origin/{current}"), format!("origin/{branch}")];
    let done = raw(
        repo::root(),
        &[
            "merge-tree",
            "--write-tree",
            "--name-only",
            &refs[0],
            &refs[1],
        ],
    );

    if done.status.code() != Some(1) {
        return Vec::new();
    }

    let out = String::from_utf8_lossy(&done.stdout).to_string();
    let names: Vec<String> = out
        .split("\n\n")
        .next()
        .unwrap_or("")
        .lines()
        .skip(1)
        .map(str::to_string)
        .collect();

    if names.is_empty() {
        vec!["(unknown file)".to_string()]
    } else {
        names
    }
}

/// The measured-change rule of the perf-doc check applied to the squash message.
pub fn perf_missing(text: &str, touched: &[String]) -> bool {
    let measure = concat!(
        r"{NUMBER}\s*{UNIT}\s*(?:->|→)\s*{NUMBER}",
        r"|{NUMBER}\s*(?:->|→)\s*{NUMBER}\s*{UNIT}(?:[^A-Za-z]|$)"
    )
    .replace("{NUMBER}", NUMBER)
    .replace("{UNIT}", UNIT);
    let measured = Regex::new(&measure)
        .expect("measurement pattern")
        .is_match(text);
    let exempt = Regex::new(r"(?m)^Perf-doc:\s*\S")
        .expect("exemption pattern")
        .is_match(text);

    measured && !exempt && !touched.iter().any(|path| path == PERF)
}

/// Pre-flight findings for `branch` (one line each); `work` is a scratch tree at `current`.
pub fn problems(branch: &str, current: &str, text: &str, work: &Path) -> Vec<String> {
    let found = conflicts(branch, current);

    if !found.is_empty() {
        return vec![format!(
            "conflicts with {current}: {}",
            found.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
        )];
    }

    let staged = raw(work, &["merge", "--squash", &format!("origin/{branch}")]);
    let mut out = Vec::new();

    if !staged.status.success() {
        let why = lead_git::lossy(&staged.stderr);
        let _ = at(work, &["reset", "--hard", "HEAD"]);

        return vec![format!(
            "squash failed: {}",
            lead_git::tail_chars(&why, 200)
        )];
    }

    let names = lead_git::quiet(work, &["diff", "--cached", "--name-only"]);
    let touched: Vec<String> = names.split_whitespace().map(str::to_string).collect();

    if touched.is_empty() {
        out.push("nothing to merge (already in the lead branch)".to_string());
    } else if perf_missing(text, &touched) {
        out.push("measured change without Perf-doc trailer or performance.md update".to_string());
    }

    let _ = at(work, &["reset", "--hard", "HEAD"]);

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_attribution_and_detects_measurements() {
        let text = "tools: speed\n\nCo-Authored-\x42y: X <x@y>\n\
                    Claude-Session: https://claude.ai/code/s\n";

        assert_eq!(strip(text), "tools: speed");
        assert!(perf_missing("startup 9.95 -> 1.85 ms", &[]));
        assert!(!perf_missing(
            "startup 9.95 -> 1.85 ms",
            &[PERF.to_string()]
        ));
        assert!(!perf_missing("x\n\nPerf-doc: generic", &[]));
        assert!(!perf_missing("fixed 3 -> 4 bugs", &[]));
    }

    fn sh(dir: &Path, args: &[&str]) {
        let done = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();

        assert!(
            done.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
    }

    fn commit(dir: &Path, file: &str, message: &str) {
        std::fs::write(dir.join(file), file).unwrap();
        sh(dir, &["add", "-A"]);
        sh(dir, &["commit", "-q", "-m", message]);
    }

    /// Lead clone of a bare origin with one base commit on `main`.
    fn sandbox(name: &str) -> std::path::PathBuf {
        let base = std::env::temp_dir().join(format!("stilra-pre-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        sh(&base, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
        sh(&base, &["clone", "-q", "origin.git", "lead"]);
        let lead = base.join("lead");

        for (key, value) in [("user.email", "t@t"), ("user.name", "t")] {
            sh(&lead, &["config", key, value]);
        }

        commit(&lead, "base.txt", "base");
        sh(&lead, &["push", "-q", "origin", "HEAD:main"]);

        lead
    }

    #[test]
    fn squash_message_skips_merge_tip_and_trailers_and_lists_all_commits() {
        let lead = sandbox("many");
        let first =
            "first change\n\nPerf-doc: not generic\nClaude-Session: https://claude.ai/code/s1";
        let second =
            "second change\n\nbody\n\nCo-Authored-\x42y: Tool <x@y>\nhttps://claude.ai/code/s2";
        sh(&lead, &["checkout", "-q", "-b", "worker/m"]);
        commit(&lead, "f0", first);
        commit(&lead, "f1", second);
        sh(&lead, &["checkout", "-q", "main"]);
        commit(&lead, "side", "side");
        sh(&lead, &["push", "-q", "origin", "main"]);
        sh(&lead, &["checkout", "-q", "worker/m"]);
        sh(
            &lead,
            &[
                "merge",
                "-q",
                "--no-ff",
                "-m",
                "Merge main into worker",
                "main",
            ],
        );
        sh(&lead, &["push", "-q", "origin", "worker/m"]);
        let text = squash_message_in(&lead, "worker/m", "main").unwrap();

        assert!(text.starts_with("second change"), "{text}");
        assert!(
            !text.contains("Merge main") && !text.contains("Tool <") && !text.contains("claude.ai")
        );
        assert!(
            text.contains("- first change") && text.contains("Perf-doc: not generic"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(lead.parent().unwrap());
    }

    #[test]
    fn single_commit_message_is_unchanged_minus_trailers() {
        let lead = sandbox("one");
        sh(&lead, &["checkout", "-q", "-b", "worker/s"]);
        commit(
            &lead,
            "f0",
            "only\n\nbody\n\nClaude-Session: https://claude.ai/code/s",
        );
        sh(&lead, &["push", "-q", "origin", "worker/s"]);

        assert_eq!(
            squash_message_in(&lead, "worker/s", "main").unwrap(),
            "only\n\nbody\n"
        );
        let _ = std::fs::remove_dir_all(lead.parent().unwrap());
    }
}
