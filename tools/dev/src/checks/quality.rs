//! Gate meaningful API and test names; rustfmt owns formatting.
//! `--baseline` records counts; `--update` only lowers them. Named paths check only those files.

mod copies;
mod registration;
mod shape;
mod written;

use super::quality_api::{api_names, test_names};
use super::quality_mask::mask;
use super::report::{STYLE, finding};
use crate::common::{Result, finish, git, repo};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

const BASELINE: &str = "tools/scripts/checks/baselines/quality-baseline";

pub type Issue = (&'static str, usize);

fn inspect_source(source: &str) -> Vec<Issue> {
    let masked = mask(source);
    let mut issues = api_names(&masked);
    issues.extend(test_names(&masked));
    issues.sort_unstable();

    issues
}

fn read(path: &str) -> Result<String> {
    let bytes = std::fs::read(repo::root().join(path)).map_err(|e| format!("{path}: {e}"))?;

    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Findings for one file; never rewrites source.
fn inspect(path: &str) -> Result<Vec<Issue>> {
    Ok(inspect_source(&read(path)?))
}

pub fn rust_sources() -> Result<Vec<String>> {
    Ok(git::working_files(&["packages", "libs", "tools"])?
        .into_iter()
        .filter(|name| name.ends_with(".rs") && Path::new(name).is_file())
        .collect())
}

fn read_baseline() -> Result<BTreeMap<(String, String), usize>> {
    let text = read(BASELINE)?;
    let mut limits = BTreeMap::new();

    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let mut parts = line.splitn(3, char::is_whitespace);
        let (Some(count), Some(rule), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(format!("{BASELINE}: malformed line: {line}"));
        };

        limits.insert(
            (path.to_string(), rule.to_string()),
            count
                .parse()
                .map_err(|_| format!("{BASELINE}: bad count: {line}"))?,
        );
    }

    Ok(limits)
}

fn write_baseline(counts: &BTreeMap<(String, String), usize>) -> Result<()> {
    let mut text = String::new();

    for ((path, rule), count) in counts {
        let _ = writeln!(text, "{count} {rule} {path}");
    }

    std::fs::write(repo::root().join(BASELINE), text).map_err(|e| format!("{BASELINE}: {e}"))
}

/// Scan `paths` in parallel; findings in path order.
fn scan(paths: &[String]) -> Result<Vec<(String, Vec<Issue>)>> {
    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    let chunk = paths.len().div_ceil(workers).max(1);
    let mut results = Vec::new();

    std::thread::scope(|scope| {
        let handles: Vec<_> = paths
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .map(|path| inspect(path).map(|issues| (path.clone(), issues)))
                        .collect::<Result<Vec<_>>>()
                })
            })
            .collect();

        for handle in handles {
            results.extend(
                handle
                    .join()
                    .map_err(|_| "quality scan panicked".to_string())??,
            );
        }

        Ok::<(), String>(())
    })?;

    Ok(results)
}

/// The concrete change that clears a finding; the baseline itself is never raised.
fn fix_for(rule: &str) -> &'static str {
    match rule {
        "single-letter-api" => "rename the single-letter name to say what it holds",
        "vague-test-name" => "rename the test to state the behavior it checks",
        _ => "rename the item; never raise the baseline",
    }
}

fn readability(paths: &[String], failures: &mut Vec<String>) -> Result<()> {
    let written = written::lines()?;
    let mut copies = copies::Search::default();
    for path in paths.iter().filter(|path| written.contains_key(*path)) {
        let source = read(path)?;
        copies.add(path, &source, &written);
        for (rule, line) in shape::inspect(path, &source, &written) {
            let (message, fix) = match rule {
                "vague-module" => (
                    "generic module name",
                    "name the responsibility of the module",
                ),
                "long-run" => (
                    "over 12 steps without a break",
                    "split the work with a blank line or comment",
                ),
                "split-chain" => (
                    "same name bound three times in a method chain",
                    "join the calls or name the intermediate values",
                ),
                "block-gap" => (
                    "next step touches a multiline block",
                    "separate the steps with a blank line",
                ),
                "busy-wait" => (
                    "busy wait keeps the thread runnable",
                    "wait for a notification or a condition",
                ),
                "packed-binding" => (
                    "three or more values unpacked immediately",
                    "bind values separately or construct their owner",
                ),
                "packed-arguments" => (
                    "tuple hides arguments",
                    "use named parameters or a parameter struct",
                ),
                _ => (
                    "tuple fields share a type",
                    "give fields names or use an array",
                ),
            };

            failures.push(finding(
                &format!("{path}:{line}"),
                rule,
                message,
                fix,
                STYLE,
            ));
        }
    }

    copies.check(failures)
}

pub fn check(paths: &[String], mode: &str) -> Result<()> {
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut locations: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();

    for (path, issues) in scan(paths)? {
        for (rule, number) in issues {
            let key = (path.clone(), rule.to_string());

            *counts.entry(key.clone()).or_default() += 1;
            locations.entry(key).or_default().push(number);
        }
    }

    if mode == "--baseline" {
        return write_baseline(&counts);
    }

    let limits = read_baseline()?;

    if mode == "--update" {
        let lowered = counts
            .iter()
            .filter_map(|(key, count)| {
                limits
                    .get(key)
                    .map(|limit| (key.clone(), (*count).min(*limit)))
            })
            .collect();

        write_baseline(&lowered)?;
    }

    let mut failures: Vec<String> = counts
        .iter()
        .filter(|(key, count)| **count > limits.get(*key).copied().unwrap_or(0))
        .map(|(key, count)| {
            let cap = limits.get(key).copied().unwrap_or(0);
            let lines: Vec<String> = locations[key].iter().map(usize::to_string).collect();
            // perf-ok: per-item string, count bounded by the input list
            let location = format!("{}:{}", key.0, locations[key][0]);

            finding(
                &location,
                &key.1,
                &format!(
                    "{count} found, baseline allows {cap} (lines {})",
                    lines.join(", ")
                ),
                fix_for(&key.1),
                STYLE,
            )
        })
        .collect();

    readability(paths, &mut failures)?;
    registration::check(paths, &mut failures)?;

    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

pub fn run(args: &[String]) -> ExitCode {
    let mode = args
        .iter()
        .find(|a| a.starts_with("--"))
        .map_or("", String::as_str);
    let named: Vec<String> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .cloned()
        .collect();

    // Legacy --fix is a read-only check. Rustfmt owns formatting now.
    let mode = if mode == "--fix" { "" } else { mode };

    if !matches!(mode, "" | "--baseline" | "--update") || (!named.is_empty() && !mode.is_empty()) {
        eprintln!("usage: check-quality [FILES...|--baseline|--update]");

        return ExitCode::from(2);
    }

    finish(if named.is_empty() {
        rust_sources().and_then(|paths| check(&paths, mode))
    } else {
        check(&named, mode)
    })
}

#[cfg(test)]
mod tests {
    use super::inspect_source;

    fn rules(source: &str) -> Vec<&'static str> {
        inspect_source(source)
            .into_iter()
            .map(|(rule, _)| rule)
            .collect()
    }

    #[test]
    fn formatting_is_not_a_quality_gate() {
        assert!(rules("fn first() {}\nfn second() {}\n").is_empty());
        let compact = "fn sample() {\n    let v = 1; let z = 2;\n    if v > 0 { drop(z); }\n}\n";
        assert!(rules(compact).is_empty());
        assert!(rules(&format!("// {}\n", "é".repeat(120))).is_empty());
    }

    #[test]
    fn names_still_explain_api_and_test_behavior() {
        assert_eq!(rules("fn a(q: u8) {}\n"), ["single-letter-api"]);
        assert!(rules("fn a(x: u8, name: u8) {}\n").is_empty());
        assert_eq!(rules("#[test]\nfn works() {}\n"), ["vague-test-name"]);
        assert!(rules("#[test]\nfn restores_focus() {}\n").is_empty());
    }
}
