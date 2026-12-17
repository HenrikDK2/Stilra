//! Non-blocking Actions cache usage: size per key prefix against the 10 GB repository limit.
//!
//! Needs `GH_TOKEN` with actions:read and `GITHUB_REPOSITORY` (owner/name). Always exits 0.
//! A key prefix is the key without its last hyphen-separated segment (usually a hash).

use super::step_summary;
use std::collections::HashMap;
use std::process::{Command, ExitCode};

/// GitHub's repository cache limit: 10 GiB.
const LIMIT_BYTES: f64 = 10.0 * 1024.0 * 1024.0 * 1024.0;
const TITLE: &str = "## Actions cache usage";

fn gib(size: f64) -> String {
    format!("{:.2} GiB", size / (1024.0 * 1024.0 * 1024.0))
}

pub fn parse(output: &str) -> Result<Vec<(String, u64)>, String> {
    output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (key, size) = line
                .split_once('\t')
                .ok_or_else(|| format!("unexpected cache row: {line:?}"))?;
            let size = size
                .trim()
                .parse()
                .map_err(|_| format!("invalid cache size in row: {line:?}"))?;

            Ok((key.to_string(), size))
        })
        .collect()
}

fn caches(repository: &str) -> Result<Vec<(String, u64)>, String> {
    let output = Command::new("gh")
        .args(["api", "--paginate"])
        .arg(format!("repos/{repository}/actions/caches?per_page=100"))
        .args(["--jq", ".actions_caches[] | [.key, .size_in_bytes] | @tsv"])
        .output()
        .map_err(|error| format!("gh: {error}"))?;

    if !output.status.success() {
        return Err(format!(
            "gh api failed with exit status {}: {}",
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }

    parse(&String::from_utf8_lossy(&output.stdout))
}

fn prefix(key: &str) -> &str {
    key.rfind('-').map_or(key, |at| &key[..at])
}

pub fn render(rows: &[(String, u64)]) -> String {
    let mut totals: Vec<(&str, u64, u64)> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();

    for (key, size) in rows {
        let name = prefix(key);
        let at = *index.entry(name).or_insert_with(|| {
            totals.push((name, 0, 0));
            totals.len() - 1
        });
        totals[at].1 += 1;
        totals[at].2 += size;
    }

    // Largest first; equal sizes keep first-seen order.
    totals.sort_by_key(|row| std::cmp::Reverse(row.2));
    let total: u64 = rows.iter().map(|row| row.1).sum();
    let mut lines = vec![
        TITLE.to_string(),
        String::new(),
        "| Key prefix | Entries | Size |".to_string(),
        "| --- | ---: | ---: |".to_string(),
    ];

    for (name, entries, size) in totals {
        lines.push(format!("| `{name}` | {entries} | {} |", gib(size as f64)));
    }

    lines.extend([
        String::new(),
        format!(
            "Total: {} entries, {} of {} limit ({:.1}%).",
            rows.len(),
            gib(total as f64),
            gib(LIMIT_BYTES),
            100.0 * total as f64 / LIMIT_BYTES
        ),
        String::new(),
    ]);

    lines.join("\n")
}

fn report() -> Result<String, String> {
    let repository = std::env::var("GITHUB_REPOSITORY")
        .map_err(|_| "GITHUB_REPOSITORY is not set".to_string())?;

    Ok(render(&caches(&repository)?))
}

pub fn run(_args: &[String]) -> ExitCode {
    let text = report().unwrap_or_else(|error| format!("{TITLE}\n\nUnavailable: {error}\n"));

    if let Err(message) = step_summary::publish(&text) {
        eprintln!("{message}");
    }

    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::{parse, prefix, render};

    #[test]
    fn prefix_drops_the_last_segment() {
        assert_eq!(prefix("linux-cargo-abc123"), "linux-cargo");
        assert_eq!(prefix("plain"), "plain");
        assert_eq!(prefix("-x"), "");
    }

    #[test]
    fn groups_by_prefix_largest_first_with_total() {
        let gib: u64 = 1024 * 1024 * 1024;
        let rows = parse(&format!("a-1\t{}\nb-1\t{}\na-2\t{gib}\n", 3 * gib, gib)).unwrap();
        let text = render(&rows);

        assert!(text.contains("| `a` | 2 | 4.00 GiB |"));
        assert!(text.find("`a`").unwrap() < text.find("`b`").unwrap());
        assert!(text.contains("Total: 3 entries, 5.00 GiB of 10.00 GiB limit (50.0%)."));
        assert!(parse("nokey\n").is_err());
    }
}
