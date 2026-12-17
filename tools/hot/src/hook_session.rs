//! `hook-session pre|post`: Claude Code hooks for the session-status tools. `pre` denies
//! `list_events` calls without `kinds` or with limit > 20; `post` replaces `list_events` and
//! `list_sessions` output with a slim summary and saves the raw JSON to a file.
//! Fail open: any error leaves the call or output untouched.

use super::hook_io::{Outcome, field, serve, specific, truthy};
use crate::common::json::Json;
use std::io::Write;
use std::process::ExitCode;

const MAX_LIMIT: i64 = 20;
const DENY: &str = "list_events needs `kinds` (e.g. [\"assistant\",\"result\"]) and limit <= 20. \
Prefer get_session for status; the output is slimmed and the raw JSON saved to a file.";

/// Python `int(x or 100)` of the `limit` argument; `None` when it is not an integer form.
fn limit_of(args: &Json) -> Option<i64> {
    match args.get("limit") {
        Json::Null => Some(100),
        Json::Num(n) if *n == 0.0 => Some(100),
        Json::Num(n) => Some(*n as i64),
        Json::Bool(flag) => Some(i64::from(*flag)),
        Json::Str(s) if s.is_empty() => Some(100),
        Json::Str(s) => s.trim().parse().ok(),
        _ => None,
    }
}

pub fn pre(data: &Json) -> Outcome {
    let args = data.get("tool_input");

    // An unparseable limit with `kinds` set is an error: it allows.
    let allowed =
        truthy(args.get("kinds")) && limit_of(args).is_none_or(|limit| limit <= MAX_LIMIT);

    if allowed {
        return Outcome::allow();
    }

    let fields = vec![
        ("permissionDecision", Json::Str("deny".to_string())),
        ("permissionDecisionReason", Json::Str(DENY.to_string())),
    ];

    Outcome::json(&specific("PreToolUse", fields))
}

fn join_texts(items: &[Json], sep: &str) -> String {
    let texts: Vec<&str> = items
        .iter()
        .filter(|b| matches!(b, Json::Obj(_)))
        .map(|b| b.get("text").as_str().unwrap_or(""))
        .collect();

    texts.join(sep)
}

fn text_of(response: &Json) -> String {
    let inner = match response {
        Json::Obj(_) => field(response, "content").unwrap_or(response),
        other => other,
    };

    match (response, inner) {
        (Json::Str(text), _) => text.clone(),
        (_, Json::Arr(items)) => join_texts(items, "\n"),
        (_, other) => other.write(),
    }
}

fn walk<'a>(node: &'a Json, out: &mut Vec<&'a Json>) {
    match node {
        Json::Obj(fields) => {
            out.push(node);
            fields.iter().for_each(|(_, v)| walk(v, out));
        }
        Json::Arr(items) => items.iter().for_each(|v| walk(v, out)),
        _ => {}
    }
}

fn content_text(node: &Json) -> String {
    match field(node, "content").or_else(|| field(node, "text")) {
        Some(Json::Arr(items)) => join_texts(items, " "),
        Some(Json::Str(text)) => text.clone(),
        _ => String::new(),
    }
}

/// Python `str()` of a scalar JSON value.
fn py_str(value: &Json) -> String {
    match value {
        Json::Str(s) => s.clone(),
        Json::Null => "None".to_string(),
        Json::Bool(true) => "True".to_string(),
        Json::Bool(false) => "False".to_string(),
        other => other.write(),
    }
}

fn last_chars(text: &str, count: usize) -> String {
    let all: Vec<char> = text.chars().collect();

    all[all.len().saturating_sub(count)..].iter().collect()
}

pub fn slim(raw: &str) -> Result<Vec<String>, String> {
    let tree = Json::parse(raw)?;
    let mut nodes = Vec::new();
    walk(&tree, &mut nodes);
    let mut lines = Vec::new();

    for n in &nodes {
        if let Some(bucket) = field(n, "status_bucket") {
            let id = [n.get("id"), n.get("session_id")]
                .into_iter()
                .find(|v| truthy(v));
            lines.push(format!(
                "{} status_bucket={}",
                id.map_or(String::new(), py_str),
                py_str(bucket)
            ));
        }
    }

    let is_assistant = |n: &Json| {
        n.get("type").as_str() == Some("assistant") || n.get("role").as_str() == Some("assistant")
    };

    for n in nodes.iter().rev().filter(|n| is_assistant(n)) {
        let mut text = content_text(n);

        if text.is_empty() {
            text = content_text(n.get("message"));
        }

        if !text.is_empty() {
            lines.push(format!("last assistant: {}", last_chars(&text, 300)));
            break;
        }
    }

    if let Some(r) = nodes
        .iter()
        .rfind(|n| n.get("type").as_str() == Some("result"))
    {
        let value = [r.get("result"), r.get("subtype")]
            .into_iter()
            .find(|v| truthy(v));
        let text: String = value
            .map_or(String::new(), py_str)
            .chars()
            .take(300)
            .collect();
        lines.push(format!("last result: {text}"));
    }

    for n in &nodes {
        let err = match n.get("error") {
            e if truthy(e) => e.clone(),
            _ if truthy(n.get("is_error")) => Json::Str(content_text(n)),
            _ => continue,
        };

        match &err {
            Json::Str(s) if !s.is_empty() => lines.push(format!("error: {s}")),
            Json::Obj(_) => lines.push(format!("error: {}", err.write())),
            _ => {}
        }
    }

    Ok(lines)
}

/// Save `raw` to a fresh private file in the temp dir and return its path.
fn save_raw(raw: &str) -> std::io::Result<std::path::PathBuf> {
    use std::os::unix::fs::OpenOptionsExt;

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());

    for attempt in 0..100 {
        let path = std::env::temp_dir().join(format!(
            "session-status-{}{stamp:x}{attempt}.json",
            std::process::id()
        ));
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path);

        match file {
            Ok(mut file) => {
                file.write_all(raw.as_bytes())?;

                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }

    Err(std::io::ErrorKind::AlreadyExists.into())
}

pub fn post(data: &Json) -> Outcome {
    let raw = text_of(data.get("tool_response"));

    let Ok(path) = save_raw(&raw) else {
        return Outcome::allow();
    };

    let Ok(mut lines) = slim(&raw) else {
        return Outcome::allow();
    };

    if lines.is_empty() {
        return Outcome::allow();
    }

    lines.push(format!("raw JSON: {}", path.display()));
    let block = Json::Obj(vec![
        ("type".to_string(), Json::Str("text".to_string())),
        ("text".to_string(), Json::Str(lines.join("\n"))),
    ]);

    Outcome::json(&specific(
        "PostToolUse",
        vec![("updatedToolOutput", Json::Arr(vec![block]))],
    ))
}

pub fn respond(input: &str, mode: &str) -> Outcome {
    let Ok(data) = Json::parse(input) else {
        return Outcome::allow();
    };

    if mode == "pre" {
        pre(&data)
    } else {
        post(&data)
    }
}

pub fn run(args: &[String]) -> ExitCode {
    let mode = args.first().cloned().unwrap_or_default();

    serve(|input| respond(input, &mode))
}
