//! Gate readability regressions by file and rule (Rust sources).
//!
//!   check-quality                 fail when a file has more findings of a rule than its baseline
//!   check-quality --baseline      record all current counts
//!   check-quality --update        lower existing limits
//!   check-quality --fix [FILES]   insert missing blank lines (only FILES when named)
//!
//! Rules: packed-items, multi-statement, unformatted-macro, body-spacing, single-letter-api,
//! vague-test-name (a test name states behaviour: two words, not "works"),
//! long-line (over 100 characters). Baseline: scripts/checks/quality-baseline, one
//! `count rule path` per line.

use super::quality_api::{api_names, macro_issues, test_names};
use super::quality_mask::mask;
use super::quality_spacing::rust_spacing;
use crate::common::rx::re;
use crate::common::{Result, finish, git, repo};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

const BASELINE: &str = "scripts/checks/quality-baseline";
const BLANK_LINE_RULES: &[&str] = &["packed-items", "body-spacing"];

pub type Issue = (&'static str, usize);

fn is_item(line: &str) -> bool {
    re(concat!(
        r"^(?:(?:pub(?:\([^)]*\))?\s+)?(?:async\s+|unsafe\s+|const\s+|extern\s+)*",
        r"(?:fn|struct|enum|trait|impl|mod|type|use|const|static|union|macro_rules)\b|#\[|///)"
    ))
    .is_match(line)
}

/// Ignore array lengths and repeats, including nested array types.
fn statement_count(line: &str) -> usize {
    let mut brackets = 0usize;
    let mut statements = 0;

    for byte in line.bytes() {
        match byte {
            b'[' => brackets += 1,
            b']' => brackets = brackets.saturating_sub(1),
            b';' if brackets == 0 => statements += 1,
            _ => {}
        }
    }

    statements
}

fn rust_issues(source: &str) -> Vec<Issue> {
    let masked = mask(source);
    let masked_lines: Vec<&str> = masked.lines().collect();
    let source_lines: Vec<&str> = source.lines().collect();
    let mut previous = "";
    let mut issues = Vec::new();

    for (index, line) in masked_lines.iter().enumerate() {
        let number = index + 1;
        let content = line.trim_start();

        let item_line = if content.is_empty() {
            source_lines[index]
        } else {
            line
        };

        if previous == "}" || previous == "};" {
            if is_item(item_line) {
                issues.push(("packed-items", number));
            }
        } else if previous == "    }" && item_line.starts_with("    ") && is_item(&item_line[4..]) {
            issues.push(("packed-items", number));
        }

        if statement_count(content) >= 2 {
            issues.push(("multi-statement", number));
        }

        previous = line.trim_end();
    }

    issues.extend(macro_issues(&masked_lines));
    issues.extend(
        rust_spacing(source, &masked)
            .into_iter()
            .map(|number| ("body-spacing", number)),
    );
    issues.extend(api_names(&masked));
    issues.extend(test_names(&masked));

    issues
}

fn inspect_source(source: &str) -> Vec<Issue> {
    let mut issues = rust_issues(source);

    for (index, line) in source.split_inclusive('\n').enumerate() {
        if line.trim_end_matches(['\r', '\n']).chars().count() > 100 {
            issues.push(("long-line", index + 1));
        }
    }

    issues.sort_unstable();

    issues
}

fn read(path: &str) -> Result<String> {
    let bytes = std::fs::read(repo::root().join(path)).map_err(|e| format!("{path}: {e}"))?;

    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Findings for one file; with `fix`, insert the missing blank lines first.
pub fn inspect(path: &str, fix: bool) -> Result<Vec<Issue>> {
    let source = read(path)?;
    let issues = inspect_source(&source);
    let gaps: std::collections::BTreeSet<usize> = issues
        .iter()
        .filter(|(rule, _)| BLANK_LINE_RULES.contains(rule))
        .map(|(_, n)| *n)
        .collect();

    if !fix || gaps.is_empty() {
        return Ok(issues);
    }

    let mut lines: Vec<String> = source.split_inclusive('\n').map(String::from).collect();

    for number in gaps.into_iter().rev() {
        let newline = if lines[number - 1].ends_with("\r\n") {
            "\r\n"
        } else {
            "\n"
        };

        lines.insert(number - 1, newline.to_string());
    }

    std::fs::write(repo::root().join(path), lines.concat()).map_err(|e| format!("{path}: {e}"))?;

    inspect(path, false)
}

pub fn rust_sources() -> Result<Vec<String>> {
    Ok(
        git::working_files(&["packages", "libs", "scripts", "tools"])?
            .into_iter()
            .filter(|name| name.ends_with(".rs") && Path::new(name).is_file())
            .collect(),
    )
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
    let text: String = counts
        .iter()
        .map(|((path, rule), count)| format!("{count} {rule} {path}\n"))
        .collect();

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
                        .map(|path| inspect(path, false).map(|issues| (path.clone(), issues)))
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

pub fn check(paths: &[String], mode: &str) -> Result<()> {
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut locations: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();

    let findings = if mode == "--fix" {
        paths
            .iter()
            .map(|path| inspect(path, true).map(|issues| (path.clone(), issues)))
            .collect::<Result<Vec<_>>>()?
    } else {
        scan(paths)?
    };

    for (path, issues) in findings {
        for (rule, number) in issues {
            let key = (path.clone(), rule.to_string());

            *counts.entry(key.clone()).or_default() += 1;
            locations.entry(key).or_default().push(number.to_string());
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

    let failures: Vec<String> = counts
        .iter()
        .filter(|(key, count)| **count > limits.get(*key).copied().unwrap_or(0))
        .map(|(key, count)| {
            let cap = limits.get(key).copied().unwrap_or(0);

            format!(
                "{}: {} {count} > {cap} (lines {})",
                key.0,
                key.1,
                locations[key].join(", ")
            )
        })
        .collect();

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

    // Fixing named files only, so agents never touch modules they do not own.
    if mode == "--fix" && !named.is_empty() {
        return finish(
            named
                .iter()
                .try_for_each(|path| inspect(path, true).map(drop)),
        );
    }

    finish(rust_sources().and_then(|paths| check(&paths, mode)))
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
    fn packed_items_and_multi_statement() {
        assert_eq!(rules("fn a() {\n}\nfn b() {\n}\n"), ["packed-items"]);
        assert_eq!(
            rules("fn a() {\n    let x = 1; let y = 2;\n}\n"),
            ["multi-statement"]
        );
        assert!(rules("fn a() {\n    let z = [0u8; 4];\n}\n").is_empty());
    }

    #[test]
    fn blocks_need_a_blank_line_and_names_need_words() {
        let blocked = "fn a() {\n    let v = 1;\n    if v > 0 {\n        drop(v);\n    }\n}\n";

        assert!(rules(blocked).contains(&"body-spacing"));
        assert_eq!(rules("fn a(q: u8) {}\n"), ["single-letter-api"]);
        assert!(rules("fn a(x: u8, name: u8) {}\n").is_empty());
    }

    #[test]
    fn long_lines_count_characters() {
        assert_eq!(rules(&format!("// {}\n", "é".repeat(98))), ["long-line"]);
        assert!(rules(&format!("// {}\n", "é".repeat(90))).is_empty());
    }
}
