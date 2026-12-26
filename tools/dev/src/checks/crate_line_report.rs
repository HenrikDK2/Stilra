//! Non-blocking crate size table: Rust src lines per crate at head versus the PR base.
//!
//! Counts come from `stilra-dev crate-sizes`, the same rule as `check-guards`. The head binary
//! runs in both trees, so the base is counted with the same counter. Always exits 0.

use super::step_summary;
use crate::common::repo;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, ExitCode};

const DEFAULT_TARGET: i64 = 25_000;
const TITLE: &str = "## Crate size (Rust src lines)";

/// Directory -> (lines, target, source of the target).
pub type Rows = BTreeMap<String, (i64, i64, String)>;

pub fn parse(output: &str) -> Result<Rows, String> {
    let mut rows = Rows::new();

    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [directory, lines, target, source] = fields[..] else {
            return Err(format!("unexpected crate-sizes row: {line:?}"));
        };
        let number = |text: &str| {
            text.trim()
                .parse::<i64>()
                .map_err(|_| format!("invalid number {text:?} in crate-sizes row"))
        };
        rows.insert(
            directory.to_string(),
            (number(lines)?, number(target)?, source.to_string()),
        );
    }

    Ok(rows)
}

fn count(tool: &Path, cwd: &Path) -> Result<Rows, String> {
    let output = Command::new(tool)
        .arg("crate-sizes")
        .current_dir(cwd)
        .output()
        .map_err(|error| format!("{}: {error}", tool.display()))?;

    if !output.status.success() {
        return Err(format!(
            "Command '{} crate-sizes' returned non-zero exit status {}.",
            tool.display(),
            output.status.code().unwrap_or(-1)
        ));
    }

    parse(&String::from_utf8_lossy(&output.stdout))
}

pub fn render(head: &Rows, base: &Rows) -> String {
    let mut lines = vec![
        TITLE.to_string(),
        String::new(),
        "| Crate | Lines | Base | Change | Target | Status |".to_string(),
        "| --- | ---: | ---: | ---: | ---: | --- |".to_string(),
    ];
    let mut names: Vec<&String> = head.keys().chain(base.keys()).collect();
    names.sort_by_key(|name| (-head.get(*name).map_or(0, |row| row.0), (*name).clone()));
    names.dedup();
    let (mut total_head, mut total_base) = (0, 0);

    for name in names {
        let (now, target, source) =
            head.get(name)
                .cloned()
                .unwrap_or((0, DEFAULT_TARGET, "default".to_string()));
        let before = base.get(name).map_or(0, |row| row.0);
        total_head += now;
        total_base += before;
        let change = now - before;
        let shown = if change == 0 {
            "0".to_string()
        } else {
            format!("{change:+}")
        };
        let mut note = if !base.contains_key(name) {
            "new"
        } else if !head.contains_key(name) {
            "removed"
        } else {
            ""
        };

        if now > target {
            note = "over target";
        }

        lines.push(format!(
            "| {name} | {now} | {before} | {shown} | {target} ({source}) | {note} |"
        ));
    }

    lines.push(format!(
        "| **Total** | {total_head} | {total_base} | {:+} | | |",
        total_head - total_base
    ));
    lines.extend([
        String::new(),
        "Advisory only: counts are raw `src/` lines, as in `check-guards`. \
         Base is the PR base SHA; the change is against it."
            .to_string(),
        String::new(),
    ]);

    lines.join("\n")
}

fn report(args: &[String]) -> Result<String, String> {
    let tool = match args.first() {
        Some(path) => repo::resolve(&repo::root().join(path)),
        None => std::env::current_exe().map_err(|error| error.to_string())?,
    };
    let base_root = repo::root().join(args.get(1).map_or(".", String::as_str));

    Ok(render(
        &count(&tool, repo::root())?,
        &count(&tool, &base_root)?,
    ))
}

pub fn run(args: &[String]) -> ExitCode {
    let text = report(args).unwrap_or_else(|error| format!("{TITLE}\n\nUnavailable: {error}\n"));

    if let Err(message) = step_summary::publish(&text) {
        eprintln!("{message}");
    }

    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::{Rows, parse, render};

    fn rows(text: &str) -> Rows {
        parse(text).unwrap()
    }

    #[test]
    fn table_marks_new_removed_over_target_and_totals() {
        let head = rows("a\t30000\t25000\tdefault\nb\t10\t100\tlisted\nn\t5\t100\tlisted\n");
        let base = rows("a\t29990\t25000\tdefault\nb\t10\t100\tlisted\ngone\t7\t100\tlisted\n");
        let text = render(&head, &base);

        assert!(text.contains("| a | 30000 | 29990 | +10 | 25000 (default) | over target |"));
        assert!(text.contains("| b | 10 | 10 | 0 | 100 (listed) |  |"));
        assert!(text.contains("| n | 5 | 0 | +5 | 100 (listed) | new |"));
        assert!(text.contains("| gone | 0 | 7 | -7 | 25000 (default) | removed |"));
        assert!(text.contains("| **Total** | 30015 | 30007 | +8 | | |"));
        assert!(text.find("| a |").unwrap() < text.find("| b |").unwrap());
        assert!(parse("a\tx\n").is_err());
    }
}
