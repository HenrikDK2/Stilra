//! `verdict`: build + affected tests for the current diff, five lines (port of verdict.py).
//!
//! Prints exactly five lines (verdict, what ran, counts, first failure file:line, log path);
//! the full log is `.target/logs/verdict.log`; the exit code is the verdict. Docs-only diffs run
//! the doc checks; anything else runs `test-crates --changed`.

use super::scope::branch_changes;
use super::util::allowed_cpus;
use super::verdict_base::{changes_since_green, context, record_green, working_tree};
use crate::common::repo;
use regex_lite::Regex;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

fn root() -> PathBuf {
    std::env::var("VERDICT_ROOT").map_or_else(|_| repo::root().to_path_buf(), PathBuf::from)
}

fn first(re: &str, lines: &[&str]) -> Option<String> {
    let re = Regex::new(re).ok()?;

    lines
        .iter()
        .find_map(|line| Some(re.captures(line)?.get(1)?.as_str().to_string()))
}

/// Run into the log. (exit code, log text)
fn run(command: &[String], log: &PathBuf) -> (i32, String) {
    let _ = std::fs::create_dir_all(log.parent().unwrap_or(&PathBuf::from(".")));
    let out = std::fs::File::create(log);

    let code = match out.and_then(|o| Ok((o.try_clone()?, o))) {
        Ok((err, out)) => Command::new(&command[0])
            .args(&command[1..])
            // The loop uses every allowed CPU for tests (the gate keeps 2: stage slots share them).
            .env(
                "RUST_TEST_THREADS",
                std::env::var("RUST_TEST_THREADS")
                    .unwrap_or_else(|_| allowed_cpus().len().max(2).to_string()),
            )
            .current_dir(root())
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .status()
            .map_or(127, |s| s.code().unwrap_or(-1)),
        Err(_) => 1,
    };

    let mut text = String::from_utf8_lossy(&std::fs::read(log).unwrap_or_default()).into_owned();

    // `tools/scripts/dev/run` keeps the full output in its own log and prints only a digest.
    if let Ok(re) = Regex::new(r"(?m)^log (\S+)$") {
        let names: Vec<String> = re.captures_iter(&text).map(|c| c[1].to_string()).collect();

        for name in names {
            if let Ok(full) = std::fs::read(root().join(&name)) {
                text.push_str(&String::from_utf8_lossy(&full));
            }
        }
    }

    (code, text)
}

/// What to run: label, command (None: nothing to run) and the tree to record when it passes.
type Plan = (String, Option<Vec<String>>, Option<String>);

fn plan() -> Plan {
    let exe =
        std::env::current_exe().map_or_else(|_| "stilra-dev".into(), |p| p.display().to_string());
    let tests = vec![exe, "test-crates".to_string(), "--no-doc".to_string()];

    let (changes, flag, record) = match changes_since_green() {
        Some((now, changes)) => (Some(changes), "--since-green", Some(now)),
        None => (branch_changes(), "--changed", working_tree()),
    };

    let Some(changes) = changes else {
        let git = |args: &[&str]| {
            Command::new("git")
                .args(args)
                .current_dir(root())
                .output()
                .ok()
        };

        let clean = git(&["status", "--porcelain"])
            .is_some_and(|o| o.status.success() && o.stdout.trim_ascii().is_empty());
        let differs = git(&["diff", "--quiet", "main"]).is_none_or(|o| !o.status.success());

        if clean && !differs {
            return ("nothing (no diff against main)".into(), None, None);
        }

        let label = "build+tests --workspace (diff unknown)".to_string();

        return (label, Some(tests), record);
    };

    if changes.is_empty() {
        return (
            "nothing (no change since the last green verdict)".into(),
            None,
            record,
        );
    }

    if changes.iter().all(|path| path.ends_with(".md")) {
        let lint = ["tools/scripts/dev/stilra-dev", "lint", "docs"];

        return (
            format!("check-docs ({} md)", changes.len()),
            Some(lint.iter().map(|s| s.to_string()).collect()),
            record,
        );
    }

    let mut scoped = tests;
    scoped.push(flag.into());
    let label = format!("build+tests {flag} ({} files)", changes.len());

    (label, Some(scoped), record)
}

fn counts(text: &str, code: i32) -> String {
    let result = Regex::new(r"(\d+) tests? run: (\d+) passed");
    let Some(line) = result
        .as_ref()
        .ok()
        .and_then(|re| text.lines().filter(|l| re.is_match(l)).last())
    else {
        return if code == 0 {
            "counts: n/a"
        } else {
            "counts: none (build or setup failure)"
        }
        .into();
    };
    let ran = result
        .ok()
        .and_then(|re| Some(re.captures(line)?[1].to_string()))
        .unwrap_or_default();
    let number = |word: &str| {
        Regex::new(&format!(r"(\d+) {word}"))
            .ok()
            .and_then(|re| re.captures(line)?[1].parse::<u64>().ok())
            .unwrap_or(0)
    };

    format!(
        "counts: {ran} run, {} passed, {} failed, {} skipped",
        number("passed"),
        number("failed"),
        number("skipped")
    )
}

fn first_failure(text: &str, code: i32) -> String {
    if code == 0 {
        return "first failure: none".into();
    }

    let lines: Vec<&str> = text.lines().collect();
    let name = first(
        r"^\s*(?:FAIL|SIGABRT|TIMEOUT)\s+\[[^\]]*\]\s+(.*\S)",
        &lines,
    )
    .unwrap_or_default();
    let mut place = first(r"panicked at (\S+?:\d+)", &lines).unwrap_or_default();

    if place.is_empty() {
        place = first(r"^\s*--> (\S+?:\d+)", &lines).unwrap_or_default();
    }

    if !place.is_empty() || !name.is_empty() {
        let place = if place.is_empty() {
            "?".to_string()
        } else {
            place
        };
        let line = format!("first failure: {place} {name}");

        return line.trim_end().chars().take(160).collect();
    }

    let tail = lines
        .iter()
        .rev()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("no output");

    format!(
        "first failure: {}",
        tail.chars().take(140).collect::<String>()
    )
}

pub fn run_verdict(_args: &[String]) -> ExitCode {
    let start = Instant::now();
    let log = root().join(".target/logs/verdict.log");
    let context_before = context();
    let (label, command, record) = plan();
    let (code, text) = command
        .as_ref()
        .map_or((0, String::new()), |c| run(c, &log));
    // Record only when nothing was edited while the tests ran.
    if let (0, Some(tree), Some(selected)) = (code, record, context_before)
        && working_tree().as_deref() == Some(tree.as_str())
    {
        record_green(&tree, &selected);
    }

    let verdict = if code == 0 {
        "ok".to_string()
    } else {
        format!("FAILED (exit {code})")
    };

    let counted = if command.is_some() {
        counts(&text, code)
    } else {
        "counts: 0 run".to_string()
    };
    println!(
        "verdict: {verdict} in {:.1} s\nran: {label}\n{counted}\n{}\nlog: {}",
        start.elapsed().as_secs_f64(),
        first_failure(&text, code),
        log.display()
    );

    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_failures() {
        let text = "Summary [ 1s] 9 tests run: 8 passed (1 slow), 1 failed, 2 skipped\n";

        assert_eq!(
            counts(text, 1),
            "counts: 9 run, 8 passed, 1 failed, 2 skipped"
        );
        assert_eq!(counts("", 1), "counts: none (build or setup failure)");
        let log = "FAIL [ 0.1s] crate::mod test_x\nthread panicked at src/a.rs:12:5:\n";

        assert_eq!(
            first_failure(log, 1),
            "first failure: src/a.rs:12 crate::mod test_x"
        );
        assert_eq!(first_failure(log, 0), "first failure: none");
    }
}
