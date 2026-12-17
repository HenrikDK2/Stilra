//! `harden-ledger OUT.md [INPUT...]`: merge findings into one Markdown table.
//!
//! An existing OUT.md is read first, so statuses and `owner` evidence set by hand survive a re-run.
//! Duplicates (same id) keep the highest severity. Exit 1 when an input is unreadable.

use super::parse::{Finding, SEVERITIES};
use super::sources::parse_path;
use crate::common::{Result, finish};
use std::collections::BTreeMap;
use std::fmt::Write as _;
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
fn existing(path: &Path) -> BTreeMap<String, Row> {
    let mut rows = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(path) else {
        return rows;
    };
    for line in text.lines() {
        let cells: Vec<&str> = line
            .trim()
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cells.len() == COLUMNS.len() && SEVERITIES.contains(&cells[2]) {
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
    rows
}

/// Rows by id from the previous ledger and every input, and the unreadable inputs.
pub fn merge(out: &Path, inputs: &[String]) -> (BTreeMap<String, Row>, Vec<String>) {
    let mut rows = existing(out);
    let mut bad = Vec::new();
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
    let (rows, bad) = merge(Path::new(out), &args[1..]);
    std::fs::write(out, render(&rows)).map_err(|error| format!("{out}: {error}"))?;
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
    for line in &bad {
        eprintln!("unreadable input {line}");
    }
    Ok(u8::from(!bad.is_empty()))
}

pub fn run(args: &[String]) -> ExitCode {
    match ledger(args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => finish(Err(error)),
    }
}
