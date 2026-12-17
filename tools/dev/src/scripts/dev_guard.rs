//! `stilra-dev dev-guard`: loud, early errors for cargo invocations made through the dev wrapper.
//!
//! `dev-guard packages ARG...` fails on an unknown -p/--package name, suggesting close ones;
//! `dev-guard zero-tests FILE` prints a hint when nextest output shows no test matched.
//! Package names come from `cargo metadata --no-deps`, cached next to Cargo.lock's mtime.
//! `STILRA_GUARD_MANIFEST` selects another workspace manifest (used by tests).

use crate::common::repo;
use crate::ops::test_packages::ratio;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::SystemTime;

const USAGE: &str = "Loud, early errors for cargo invocations made through the dev wrapper.\n\n    dev-guard packages ARG...   fail on an unknown -p/--package name, suggesting close ones\n    dev-guard zero-tests FILE   print a hint when nextest output shows no test matched";
const ZERO: &[&str] = &["no tests to run", "Starting 0 tests", "0 tests, 0 binaries"];
const HINT: &str = "hint: no tests matched. nextest filters match the full test path, which uses `::` (for example `composed::tests`), not `.` or `/`; check the package with -p and list candidates with `cargo nextest list -p PACKAGE`.";

fn manifest() -> PathBuf {
    match std::env::var_os("STILRA_GUARD_MANIFEST").filter(|v| !v.is_empty()) {
        Some(given) => PathBuf::from(given),
        None => repo::root().join("Cargo.toml"),
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Every `"name":"..."` value inside the `packages` array of `cargo metadata --no-deps`.
fn package_names(text: &str) -> Vec<String> {
    let json = match crate::common::json::Json::parse(text) {
        Ok(json) => json,
        Err(_) => return Vec::new(),
    };
    let mut found: Vec<String> = json
        .get("packages")
        .items()
        .iter()
        .filter_map(|p| p.get("name").as_str().map(str::to_string))
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// Workspace package names, cached until Cargo.lock or the manifest changes.
fn names(path: &Path) -> Vec<String> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let cache = parent.join(".target/dev-env/package-names");
    let newest = [path.to_path_buf(), path.with_file_name("Cargo.lock")]
        .iter()
        .filter_map(|p| modified(p))
        .max();

    if let (Some(stamp), Some(newest)) = (modified(&cache), newest.or(Some(SystemTime::UNIX_EPOCH)))
        && stamp >= newest
        && let Ok(text) = std::fs::read_to_string(&cache)
    {
        return text.split_whitespace().map(str::to_string).collect();
    }

    let Ok(out) = Command::new("cargo")
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
            "--manifest-path",
        ])
        .arg(path)
        .output()
    else {
        return Vec::new();
    };

    if !out.status.success() {
        return Vec::new();
    }

    let found = package_names(&String::from_utf8_lossy(&out.stdout));
    let _ = std::fs::create_dir_all(cache.parent().unwrap_or(Path::new(".")));
    let _ = std::fs::write(&cache, format!("{}\n", found.join("\n")));

    found
}

/// Package specs after cargo's own `-p`, `-pNAME`, `--package NAME`, `--package=NAME`.
fn requested(args: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    let mut items = args.iter();

    while let Some(arg) = items.next() {
        if arg == "--" {
            break;
        } else if arg == "-p" || arg == "--package" {
            found.push(items.next().cloned().unwrap_or_default());
        } else if let Some(rest) = arg.strip_prefix("--package=") {
            found.push(rest.to_string());
        } else if arg.len() > 2 && arg.starts_with("-p") && !arg.starts_with("--") {
            found.push(arg[2..].to_string());
        }
    }

    found
}

/// difflib `get_close_matches(word, known, n=3, cutoff=0.5)`: best score first, ties by name descending.
fn close(word: &str, known: &[String]) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    let mut scored: Vec<(f64, &String)> = known
        .iter()
        .map(|name| (ratio(&chars, &name.chars().collect::<Vec<_>>()), name))
        .filter(|(score, _)| *score >= 0.5)
        .collect();
    scored.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.cmp(a.1)));

    scored
        .into_iter()
        .take(3)
        .map(|(_, name)| name.clone())
        .collect()
}

/// The error lines for unknown package specs (empty when all are known or unverifiable).
fn problems(wanted: &[String], known: &[String]) -> Vec<String> {
    let mut errors = Vec::new();

    for spec in wanted {
        let name = spec.split('@').next().unwrap_or("");

        if name.is_empty() || name.contains(['*', '?', '[']) || known.iter().any(|k| k == name) {
            continue;
        }

        let near = close(name, known);
        let guess = if near.is_empty() {
            String::new()
        } else {
            format!("; did you mean {}?", near.join(" or "))
        };
        errors.push(format!("error: unknown package {name}{guess}"));
    }

    errors
}

fn packages(args: &[String]) -> ExitCode {
    let wanted = requested(args);

    if wanted.is_empty() {
        return ExitCode::SUCCESS;
    }

    let known = names(&manifest());
    let errors = problems(&wanted, &known);

    if known.is_empty() || errors.is_empty() {
        return ExitCode::SUCCESS;
    }

    for line in errors {
        eprintln!("{line}");
    }

    ExitCode::from(2)
}

fn zero_tests(path: &str) -> ExitCode {
    if let Ok(bytes) = std::fs::read(path) {
        let text = String::from_utf8_lossy(&bytes);

        if ZERO.iter().any(|needle| text.contains(needle)) || has_zero_run(&text) {
            eprintln!("{HINT}");
        }
    }

    ExitCode::SUCCESS
}

/// The `\b0 tests run\b` pattern: a standalone `0` right before ` tests run`.
fn has_zero_run(text: &str) -> bool {
    text.match_indices("0 tests run").any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + "0 tests run".len()..].chars().next();
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');

        !word(before) && !word(after)
    })
}

pub fn run(args: &[String]) -> ExitCode {
    match args {
        [cmd, rest @ ..] if cmd == "packages" && !rest.is_empty() => packages(rest),
        [cmd, file] if cmd == "zero-tests" => zero_tests(file),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn requested_reads_every_cargo_spelling_and_stops_at_double_dash() {
        let args = strings(&[
            "build",
            "-p",
            "a",
            "--package=b",
            "-pc",
            "--package",
            "d",
            "--",
            "-p",
            "x",
        ]);
        assert_eq!(requested(&args), strings(&["a", "b", "c", "d"]));
        assert_eq!(requested(&strings(&["-p"])), strings(&[""]));
        assert!(requested(&strings(&["--workspace", "--profile"])).is_empty());
    }

    #[test]
    fn unknown_names_suggest_close_ones_and_globs_are_skipped() {
        let known = strings(&["stilra-alpha", "stilra-beta"]);
        let wanted = strings(&["stilra-alpa", "stilra-*", "stilra-beta@0.1.0", "zzzz"]);
        assert_eq!(
            problems(&wanted, &known),
            [
                "error: unknown package stilra-alpa; did you mean stilra-alpha or stilra-beta?",
                "error: unknown package zzzz"
            ]
        );
    }

    #[test]
    fn zero_run_needs_word_boundaries() {
        assert!(has_zero_run("ok\n0 tests run\n"));
        assert!(!has_zero_run("10 tests run"));
        assert!(!has_zero_run("0 tests running"));
    }

    #[test]
    fn metadata_names_are_sorted_and_unique() {
        let text = r#"{"packages":[{"name":"b"},{"name":"a"},{"name":"b"}]}"#;
        assert_eq!(package_names(text), strings(&["a", "b"]));
        assert!(package_names("nope").is_empty());
    }
}
