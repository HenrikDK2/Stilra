//! Short default output for git, grep and fmt. Options given on the command line are never
//! overridden; the full output is always in the log.

use crate::{execute, log};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

const GIT_LINES: usize = 60;
const GREP_WHOLE: usize = 20;
const GREP_FILES: usize = 15;
const GREP_MATCHES: usize = 20;
const FMT_FILES: usize = 20;
const WIDTH: usize = 160;

fn short(line: &str) -> String {
    match line.char_indices().nth(WIDTH) {
        None => line.to_string(),
        Some((at, _)) => format!("{}…", &line[..at]),
    }
}

/// Without a flag, `status` is short with the branch, `log` is ten one-liners and `show` is a
/// stat. Any flag means the caller chose the shape.
pub fn git_defaults(args: &mut Vec<String>, at: usize) {
    if args[at + 1..].iter().any(|a| a.starts_with('-')) {
        return;
    }
    let extra: &[&str] = match args[at].as_str() {
        "status" => &["--short", "--branch"],
        "log" => &["-n", "10", "--oneline"],
        "show" => &["--stat"],
        _ => &[],
    };
    for (n, flag) in extra.iter().enumerate() {
        args.insert(at + 1 + n, (*flag).to_string());
    }
}

/// The first lines, then where the rest is.
pub fn bounded(log: &str, log_path: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    let mut out: Vec<String> = lines.iter().take(GIT_LINES).map(|l| short(l)).collect();
    if lines.len() > GIT_LINES {
        let more = lines.len() - GIT_LINES;
        out.push(format!("cut: {more} lines; full output: {log_path}"));
    }
    out.join("\n")
}

/// A short result as is; a long one as counts per file and the first matches.
pub fn grep_summary(log: &str, log_path: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    if lines.len() <= GREP_WHOLE {
        return lines
            .iter()
            .map(|l| short(l))
            .collect::<Vec<_>>()
            .join("\n");
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for line in &lines {
        *counts
            .entry(line.split(':').next().unwrap_or(line))
            .or_default() += 1;
    }
    let mut ranked: Vec<(&str, usize)> = counts.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let mut out = vec![format!("{} matches in {} files", lines.len(), ranked.len())];
    out.extend(
        ranked
            .iter()
            .take(GREP_FILES)
            .map(|(file, n)| format!("{n:>5} {file}")),
    );
    if ranked.len() > GREP_FILES {
        out.push(format!("cut: {} more files", ranked.len() - GREP_FILES));
    }
    out.push("first matches:".to_string());
    out.extend(lines.iter().take(GREP_MATCHES).map(|l| short(l)));
    out.push(format!(
        "cut: {} more matches; full output: {log_path}",
        lines.len() - GREP_MATCHES
    ));
    out.join("\n")
}

/// Paths from rustfmt's `Diff in PATH:LINE:` or `Diff in PATH at line N:` lines, once each.
pub fn diff_files(log: &str) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for line in log.lines() {
        let Some(rest) = line.strip_prefix("Diff in ") else {
            continue;
        };
        let rest = rest.trim_end_matches(':');
        let path = match rest.split_once(" at line ") {
            Some((path, _)) => path,
            None => rest.rsplit_once(':').map_or(rest, |(path, _)| path),
        };
        if !files.iter().any(|f| f == path) {
            files.push(path.to_string());
        }
    }
    files
}

/// Check first to learn which files change, then format. One line when nothing changed.
pub fn format(args: &[String], cwd: &Path) -> io::Result<(String, i32)> {
    let mut check = args.to_vec();
    if !check.iter().any(|a| a == "--") {
        check.push("--".to_string());
    }
    check.push("--check".to_string());
    let (file, path) = log::create(cwd)?;
    let code = execute(&check, file)?;
    let log = String::from_utf8_lossy(&std::fs::read(&path)?).into_owned();
    let shown = path.display();
    let files = diff_files(&log);
    if code == 0 {
        return Ok((format!("fmt: clean log: {shown}"), 0));
    }
    if files.is_empty() {
        let tail: Vec<&str> = log.lines().rev().take(40).collect();
        let body = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
        return Ok((
            format!("{body}\nFAILED exit {code}: fmt log: {shown}"),
            code,
        ));
    }
    let (file, path) = log::create(cwd)?;
    let code = execute(args, file)?;
    if code != 0 {
        let log = String::from_utf8_lossy(&std::fs::read(&path)?).into_owned();
        return Ok((
            format!("{log}\nFAILED exit {code}: fmt log: {}", path.display()),
            code,
        ));
    }
    let mut out = vec![format!("fmt: {} files changed", files.len())];
    out.extend(files.iter().take(FMT_FILES).cloned());
    if files.len() > FMT_FILES {
        out.push(format!("cut: {} more files", files.len() - FMT_FILES));
    }
    Ok((out.join("\n"), 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults(line: &str) -> String {
        let mut args: Vec<String> = line.split(' ').map(str::to_string).collect();
        let at = args
            .iter()
            .position(|a| !a.starts_with('-') && a != "git")
            .unwrap_or(1);
        git_defaults(&mut args, at);
        args.join(" ")
    }

    #[test]
    fn git_defaults_apply_only_without_flags() {
        assert_eq!(defaults("git status"), "git status --short --branch");
        assert_eq!(defaults("git log"), "git log -n 10 --oneline");
        assert_eq!(defaults("git show HEAD"), "git show --stat HEAD");
        assert_eq!(defaults("git log -n 50"), "git log -n 50");
        assert_eq!(defaults("git show -p"), "git show -p");
    }

    #[test]
    fn grep_counts_files_and_cuts_matches() {
        let log = ["src/0.rs:1:x\n", "src/1.rs:1:x\n", "src/2.rs:1:x\n"]
            .repeat(10)
            .concat();
        let out = grep_summary(&log, "L");
        assert!(
            out.starts_with("30 matches in 3 files\n   10 src/0.rs"),
            "{out}"
        );
        assert!(
            out.contains("cut: 10 more matches; full output: L"),
            "{out}"
        );
        assert_eq!(grep_summary("a:1:x\n", "L"), "a:1:x");
    }

    #[test]
    fn rustfmt_diff_lines_name_each_file_once() {
        let log = "Diff in /w/a.rs:3:\n-x\nDiff in /w/a.rs:9:\nDiff in /w/b.rs at line 2:\n";
        assert_eq!(diff_files(log), ["/w/a.rs", "/w/b.rs"]);
    }
}
