//! Ledger rows from a Claude Code transcript, a ledger TSV (also the legacy lead ledger) or a
//! Codex rollout; `load_all` keeps rows repeated across resumed sessions once.

use super::ledger_codex;
use super::ledger_row::{
    COLUMNS, Row, first, number, refused, size, size_text, tool_class, truthy,
};

use super::ledger_tsv;

use super::transcript_stats::stamp;
use crate::common::Result;
use crate::common::json::Json;
use crate::common::rx::re;
use std::collections::HashMap;

pub fn lines_of(path: &str) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;

    Ok(text.lines().map(str::to_string).collect())
}

pub fn parse_stamp(text: &str) -> f64 {
    if text.is_empty() { 0.0 } else { stamp(text) }
}

fn session_of(path: &str) -> String {
    let base = path.rsplit('/').next().unwrap_or(path);

    base.split('.')
        .next()
        .unwrap_or("")
        .chars()
        .take(8)
        .collect()
}

fn blocks_of(message: &Json) -> Vec<Json> {
    match message.get("content") {
        Json::Arr(items) => items.clone(),
        Json::Null => Vec::new(),
        text => {
            let kind = ("type".to_string(), Json::Str("text".into()));
            vec![Json::Obj(vec![kind, ("text".to_string(), text.clone())])]
        }
    }
}

fn model_call(session: &str, ts: f64, message: &Json) -> Row {
    let usage = message.get("usage");
    let split = usage.get("cache_creation");
    let mut row = Row::new(session, ts, "call");
    row.model = message.get("model").as_str().unwrap_or("").to_string();
    row.input = number(usage, "input_tokens");
    row.cache_read = number(usage, "cache_read_input_tokens");
    row.cache_write = number(usage, "cache_creation_input_tokens");
    row.write_1h = number(split, "ephemeral_1h_input_tokens");
    row.output = number(usage, "output_tokens");
    row.reasoning = number(usage.get("output_tokens_details"), "thinking_tokens");
    row.name = "text".into();

    row
}

type Uses = HashMap<String, (String, String, String)>;

fn assistant(
    rows: &mut Vec<Row>,
    uses: &mut Uses,
    seen: &mut Vec<String>,
    where_: (&str, f64),
    record: &Json,
) {
    let (session, ts) = where_;
    let message = record.get("message");
    let key = first(&[message.get("id"), record.get("uuid")])
        .as_str()
        .unwrap_or("")
        .to_string();

    if !seen.contains(&key) {
        seen.push(key);
        rows.push(model_call(session, ts, message));
    }

    let Some(call_at) = rows.iter().rposition(|row| row.kind == "call") else {
        return;
    };

    for block in blocks_of(message) {
        if block.get("type").as_str() == Some("tool_use") {
            let name = block.get("name").as_str().unwrap_or("?").to_string();
            let (cls, key) = tool_class(&name, block.get("input"));
            let id = block.get("id").as_str().unwrap_or("").to_string();
            uses.insert(id, (name.clone(), cls.clone(), key.clone()));

            if rows[call_at].name == "text" {
                rows[call_at].name.clone_from(&name);
            }

            let mut row = Row::new(session, ts, "tool_use");
            (row.name, row.cls, row.key, row.bytes) = (name, cls, key, size(block.get("input")));
            rows.push(row);
        } else {
            let text = first(&[block.get("text"), block.get("thinking")]);
            rows[call_at].bytes += size(text);
        }
    }
}

fn user(rows: &mut Vec<Row>, uses: &Uses, where_: (&str, f64), record: &Json) {
    let (session, ts) = where_;
    let content = blocks_of(record.get("message"));

    if truthy(record.get("isCompactSummary")) {
        let mut row = Row::new(session, ts, "compact");
        row.bytes = size(&Json::Arr(content));
        rows.push(row);

        return;
    }

    for block in content {
        if block.get("type").as_str() == Some("tool_result") {
            let id = block.get("tool_use_id").as_str().unwrap_or("");
            let (name, cls, key) =
                uses.get(id)
                    .cloned()
                    .unwrap_or(("?".into(), String::new(), String::new()));
            let body = block.get("content");

            let class = if refused(body) {
                "refusal".to_string()
            } else if truthy(block.get("is_error")) {
                "error".to_string()
            } else {
                cls
            };
            let mut row = Row::new(session, ts, "tool_result");
            (row.name, row.cls, row.key, row.bytes) =
                (name, class, key, size(&body_or_empty(body)));
            rows.push(row);
        } else {
            let text = block.get("text").as_str().unwrap_or("");
            let notice =
                re(r"^\s*<(?:task-notification|system-reminder|cross-session|child-session-event)");
            let mut row = Row::new(
                session,
                ts,
                if notice.is_match(text) {
                    "notification"
                } else {
                    "user"
                },
            );
            row.bytes = size_text(text);
            rows.push(row);
        }
    }
}

fn body_or_empty(body: &Json) -> Json {
    body.clone()
}

fn attachment(rows: &mut Vec<Row>, where_: (&str, f64), record: &Json) {
    let (session, ts) = where_;
    let attached = record.get("attachment");

    let attached = if truthy(attached) {
        attached
    } else {
        &Json::Null
    };
    let kind = attached.get("type").as_str().unwrap_or("");

    let what = match kind {
        "queued_command" => "user",
        other if other.starts_with("hook") => "hook",
        _ => "reminder",
    };

    let hook = first(&[attached.get("hookName"), attached.get("hookEvent")]);
    let rendered = first(&[
        record.get("rendered"),
        attached.get("content"),
        attached.get("prompt"),
    ]);
    let mut row = Row::new(session, ts, what);
    row.name = hook.as_str().unwrap_or("").to_string();
    row.cls = kind.to_string();
    row.bytes = size(rendered);
    rows.push(row);
}

/// Claude Code transcript: one call row per message id; content blocks follow as events.
pub fn parse_claude(path: &str) -> Result<Vec<Row>> {
    let (mut rows, mut seen, mut uses) = (Vec::new(), Vec::new(), Uses::new());
    let session = session_of(path);

    for line in lines_of(path)?
        .iter()
        .filter(|line| !line.trim().is_empty())
    {
        let record = Json::parse(line).map_err(|error| format!("{path}: {error}"))?;
        let ts = parse_stamp(record.get("timestamp").as_str().unwrap_or(""));
        let where_ = (session.as_str(), ts);

        match record.get("type").as_str() {
            Some("assistant") => assistant(&mut rows, &mut uses, &mut seen, where_, &record),
            Some("user") => user(&mut rows, &uses, where_, &record),
            Some("attachment") => attachment(&mut rows, where_, &record),
            Some("system") if record.get("subtype").as_str() == Some("compact_boundary") => {
                rows.push(Row::new(&session, ts, "compact"));
            }
            _ => {}
        }
    }

    Ok(rows)
}

pub fn load(path: &str) -> Result<Vec<Row>> {
    if path.ends_with(".tsv") || path.ends_with(".txt") {
        return ledger_tsv::parse_tsv(path);
    }

    let first_line = lines_of(path)?.into_iter().next().unwrap_or_default();
    let codex = first_line.contains("\"payload\"")
        && ["session_meta", "turn_context", "event_msg"]
            .iter()
            .any(|key| first_line.contains(key));

    if codex {
        ledger_codex::parse_codex(path)
    } else {
        parse_claude(path)
    }
}

/// Rows of all files; unless `raw`, rows repeated in another session are kept once.
///
/// A resumed or continued Claude Code session copies its parent's history into its own file; the
/// copy keeps timestamps and usage, so identical rows are one event. The smaller session keeps
/// them (the original), the larger keeps only its own rows.
pub fn load_all(paths: &[String], raw: bool) -> Result<Vec<Row>> {
    let mut rows = Vec::new();

    for path in paths {
        rows.extend(load(path)?);
    }

    if raw {
        return Ok(rows);
    }

    let mut sessions: Vec<(String, Vec<Row>)> = Vec::new();

    for row in rows {
        match sessions.iter().position(|(name, _)| *name == row.session) {
            Some(at) => sessions[at].1.push(row),
            None => sessions.push((row.session.clone(), vec![row])),
        }
    }

    sessions.sort_by_key(|(_, items)| items.len());
    let (mut seen, mut kept) = (HashMap::new(), Vec::new());

    for (session, items) in sessions {
        for row in items {
            let identity = (
                row.ts.to_bits(),
                row.kind.clone(),
                row.context(),
                row.output,
                row.bytes,
                row.name.clone(),
            );

            if *seen.entry(identity).or_insert_with(|| session.clone()) == session {
                kept.push(row);
            }
        }
    }

    kept.sort_by(|left, right| {
        left.session
            .cmp(&right.session)
            .then(left.ts.total_cmp(&right.ts))
    });

    Ok(kept)
}

pub fn header() -> String {
    COLUMNS.join("\t")
}
