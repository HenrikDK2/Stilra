//! `ledger-status`: merge per-package status files (`id | status | reason`) into the ledger.

use super::render::COLUMNS;
use crate::common::Result;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Whether `status` is final; accepted and `owner-only evidence` need no reason.
fn final_status(status: &str, reason: &str) -> bool {
    match status {
        "accepted" | "owner-only evidence" => true,
        "rejected" | "no action" => !reason.is_empty(),
        other => other
            .strip_prefix("switch ")
            .is_some_and(|name| !name.trim().is_empty()),
    }
}

fn updates(files: &[String]) -> Result<BTreeMap<String, (String, String)>> {
    let mut map = BTreeMap::new();
    for file in files {
        let body = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        for line in body
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            let cells: Vec<&str> = line.splitn(3, '|').map(str::trim).collect();
            if cells.len() < 2 || !cells[0].starts_with('L') {
                continue;
            }
            let reason = cells.get(2).copied().unwrap_or("");
            map.insert(
                cells[0].to_owned(),
                (cells[1].to_ascii_lowercase(), reason.replace('|', "/")),
            );
        }
    }
    Ok(map)
}

pub fn merge(ledger: &str, files: &[String]) -> Result<()> {
    let text = std::fs::read_to_string(ledger).map_err(|e| format!("{ledger}: {e}"))?;
    let updates = updates(files)?;
    let (status_at, note_at) = (
        COLUMNS.iter().position(|c| *c == "status"),
        COLUMNS.iter().position(|c| *c == "note"),
    );
    let (Some(status_at), Some(note_at)) = (status_at, note_at) else {
        return Err("ledger columns".into());
    };
    let mut open = Vec::new();
    let mut out = String::new();
    for line in text.lines() {
        let mut cells: Vec<String> = line
            .trim_matches('|')
            .split('|')
            .map(|c| c.trim().to_owned())
            .collect();
        let is_row = line.starts_with("| L") && cells.len() == COLUMNS.len();
        if is_row {
            if let Some((status, reason)) = updates.get(&cells[0]) {
                cells[status_at] = status.clone();
                cells[note_at] = reason.clone();
            }
            if !final_status(&cells[status_at], &cells[note_at]) {
                open.push(cells[0].clone());
            }
            let _ = writeln!(out, "| {} |", cells.join(" | "));
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    std::fs::write(ledger, out).map_err(|e| format!("{ledger}: {e}"))?;
    if open.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{} rows without a final status: {}",
        open.len(),
        open.join(", ")
    ))
}
