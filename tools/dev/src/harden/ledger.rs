//! `harden-ledger OUT.md [INPUT...]`: merge findings into one Markdown table.
//!
//! An existing OUT.md is read first, so statuses and `owner` evidence set by hand survive a re-run.
//! Duplicates (same id) keep the highest severity. Exit 1 when an input is unreadable.

use super::parse::{Finding, SEVERITIES};
use super::sources::parse_path;
use crate::common::{Result, finish};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::ErrorKind;
use std::path::Path;
use std::process::ExitCode;

const COLUMNS: [&str; 7] = [
    "id",
    "class sec/bug",
    "severity",
    "source",
    "file",
    "evidence cloud/owner",
    "status",
];

pub struct Row {
    pub finding: Finding,
    pub status: String,
}

fn rank(severity: &str) -> usize {
    SEVERITIES.iter().position(|s| *s == severity).unwrap_or(9)
}

fn cell(text: &str) -> String {
    text.replace('|', "/")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Rows of a previous ledger, so statuses survive a re-run.
fn existing(path: &Path) -> Result<BTreeMap<String, Row>> {
    let mut rows = BTreeMap::new();
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(rows),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let mut lines = text.lines();
    let header = format!("| {} |", COLUMNS.join(" | "));
    let separator = format!("|{}", "---|".repeat(COLUMNS.len()));
    if lines.next() != Some(header.as_str()) || lines.next() != Some(separator.as_str()) {
        return Err(format!("{}: invalid ledger header", path.display()));
    }

    for (index, line) in lines
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
    {
        let cells: Vec<&str> = line
            .trim()
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cells.len() != COLUMNS.len()
            || !SEVERITIES.contains(&cells[2])
            || !matches!(cells[1], "sec" | "bug")
            || cells.iter().any(|cell| cell.is_empty())
            || rows.contains_key(cells[0])
        {
            return Err(format!(
                "{}:{}: invalid ledger row",
                path.display(),
                index + 3
            ));
        }
        {
            let finding = Finding {
                id: cells[0].into(),
                class: cells[1].into(),
                severity: cells[2].into(),
                source: cells[3].into(),
                file: cells[4].into(),
                evidence: cells[5].into(),
                cause: String::new(),
            };
            rows.insert(
                finding.id.clone(),
                Row {
                    finding,
                    status: cells[6].into(),
                },
            );
        }
    }
    Ok(rows)
}

/// Rows by id from the previous ledger and every input, and the unreadable inputs.
pub fn merge(out: &Path, inputs: &[String]) -> (BTreeMap<String, Row>, Vec<String>) {
    let (mut rows, mut bad) = match existing(out) {
        Ok(rows) => (rows, Vec::new()),
        Err(error) => (BTreeMap::new(), vec![error]),
    };
    for input in inputs {
        match parse_path(Path::new(input)) {
            Err(error) => bad.push(error),
            Ok(found) => {
                for item in found {
                    match rows.get_mut(&item.id) {
                        None => {
                            rows.insert(
                                item.id.clone(),
                                Row {
                                    finding: item,
                                    status: "open".into(),
                                },
                            );
                        }
                        Some(old) if rank(&item.severity) < rank(&old.finding.severity) => {
                            old.finding.severity = item.severity;
                        }
                        Some(_) => {}
                    }
                }
            }
        }
    }
    (rows, bad)
}

pub fn render(rows: &BTreeMap<String, Row>) -> String {
    let mut ordered: Vec<&Row> = rows.values().collect();
    ordered.sort_by_key(|row| (rank(&row.finding.severity), row.finding.id.clone()));
    let mut text = format!(
        "| {} |\n|{}\n",
        COLUMNS.join(" | "),
        "---|".repeat(COLUMNS.len())
    );
    for row in ordered {
        let f = &row.finding;
        let cells = [
            &f.id,
            &f.class,
            &f.severity,
            &f.source,
            &f.file,
            &f.evidence,
            &row.status,
        ];
        let cells: Vec<String> = cells.iter().map(|c| cell(c)).collect();
        let _ = writeln!(text, "| {} |", cells.join(" | "));
    }
    text
}

fn ledger(args: &[String]) -> Result<u8> {
    let Some(out) = args.first().filter(|a| !a.starts_with('-')) else {
        return Err("usage: just harden-ledger OUT.md [INPUT...]".into());
    };

    let path = Path::new(out);
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path.with_extension("ledger.lock"))
        .map_err(|error| format!("{out}: {error}"))?;
    lock.lock().map_err(|error| format!("{out}: {error}"))?;
    let (rows, bad) = merge(path, &args[1..]);
    if !bad.is_empty() {
        return Err(bad.join("\n"));
    }

    crate::common::persist::write(path, render(&rows).as_bytes())
        .map_err(|error| format!("{out}: {error}"))?;
    let counts: Vec<String> = SEVERITIES
        .iter()
        .map(|s| {
            format!(
                "{s}={}",
                rows.values().filter(|r| r.finding.severity == *s).count()
            )
        })
        .collect();
    let open = rows.values().filter(|r| r.status == "open").count();
    println!(
        "harden-ledger: {} findings ({open} open) {} -> {out}",
        rows.len(),
        counts.join(" ")
    );
    Ok(0)
}

pub fn run(args: &[String]) -> ExitCode {
    match ledger(args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => finish(Err(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::TempDir;

    #[test]
    fn invalid_prior_or_new_rows_leave_the_ledger_as_it_was() {
        let temp = TempDir::new("ledger-rollback");
        let out = temp.write("out.md", "previous manual notes");
        let input = temp.write("findings.md", "X-1 | sec | high | src/lib.rs | event\n");
        let args = [&out, &input].map(|p| p.display().to_string());
        assert!(ledger(&args).is_err());
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            "previous manual notes"
        );

        let previous = render(&BTreeMap::new());
        std::fs::write(&out, &previous).unwrap();
        std::fs::write(input, "X-1 | sec | high | src/lib.rs\n").unwrap();
        assert!(ledger(&args).is_err());
        assert_eq!(std::fs::read_to_string(out).unwrap(), previous);
    }
}
