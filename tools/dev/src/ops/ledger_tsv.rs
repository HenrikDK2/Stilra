//! Ledger TSV reader: files from `token-ledger ledger` and the legacy lead ledger.

use super::ledger_load::{lines_of, parse_stamp};
use super::ledger_row::{Row, classify_command, digest};
use crate::common::Result;
use std::collections::HashMap;

fn legacy_number(cells: &HashMap<&str, &str>, key: &str) -> Result<i64> {
    let text = cells.get(key).copied().unwrap_or("");

    if text.is_empty() {
        return Ok(0);
    }

    text.parse::<i64>()
        .map_err(|error| format!("{key}: {text:?}: {error}"))
}

/// Ledger TSV from `ledger`, or the legacy lead ledger (usage on first block of a call).
pub fn parse_tsv(path: &str) -> Result<Vec<Row>> {
    let (mut rows, mut queue) = (Vec::<Row>::new(), Vec::<Row>::new());
    let lines = lines_of(path)?;
    let Some(head) = lines.first() else {
        return Ok(rows);
    };

    let header: Vec<&str> = head.split('\t').collect();
    let legacy = !header.contains(&"write_1h");

    for line in lines.iter().skip(1).filter(|line| !line.trim().is_empty()) {
        let cells: HashMap<&str, &str> = header.iter().copied().zip(line.split('\t')).collect();
        let text = |key: &str| cells.get(key).copied().unwrap_or("").to_string();
        let mut row = Row::new(&text("session"), parse_stamp(&text("ts")), &text("kind"));
        row.model = text("model");
        row.name = text("name");
        row.cls = text("cls");
        row.key = text("key");

        for (slot, key) in [
            (&mut row.input, "input"),
            (&mut row.cache_read, "cache_read"),
            (&mut row.cache_write, "cache_write"),
            (&mut row.output, "output"),
            (&mut row.write_1h, "write_1h"),
            (&mut row.reasoning, "reasoning"),
            (&mut row.bytes, "bytes"),
        ] {
            *slot = legacy_number(&cells, key)?;
        }

        if legacy && row.kind == "call" {
            if row.context() + row.output == 0 && !rows.is_empty() && row.model != "<synthetic>" {
                if let Some(call) = rows.iter_mut().rev().find(|other| other.kind == "call") {
                    call.bytes += row.bytes;
                }

                continue;
            }

            row.write_1h = row.cache_write;
        }

        if legacy && row.kind == "tool_use" {
            let (name, command) = row.name.split_once(':').unwrap_or((row.name.as_str(), ""));
            let (name, command) = (name.to_string(), command.to_string());
            row.cls = if command.is_empty() {
                String::new()
            } else {
                classify_command(&command).into()
            };
            row.key = digest(&command);

            let call = rows.iter_mut().rev().find(|other| other.kind == "call");

            if let Some(call) = call.filter(|call| call.name == "text") {
                call.name.clone_from(&name);
            }

            row.name = name;
            queue.push(row.clone());
        }

        if legacy && row.kind == "tool_result" {
            let found = queue
                .iter()
                .position(|use_| use_.name == row.name && use_.session == row.session);

            if let Some(at) = found {
                let used = queue.remove(at);
                row.cls = used.cls;
                row.key = used.key;
            }
        }

        if row.kind == "call" && row.model == "<synthetic>" {
            row.kind = "reminder".into();
            row.cls = "synthetic".into();
        }

        rows.push(row);
    }

    Ok(rows)
}
