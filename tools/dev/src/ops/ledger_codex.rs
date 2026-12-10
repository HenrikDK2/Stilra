//! Codex rollout parser (`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`).
//!
//! Rollout lines are {timestamp, type, payload}: `session_meta`, `turn_context` (model),
//! `response_item` (messages, reasoning, function calls and outputs), `event_msg` `token_count`
//! (usage of the last request; OpenAI input tokens include the cached ones) and `compacted`.

use super::ledger_load::{lines_of, parse_stamp};
use super::ledger_row::{Row, first, number, size, size_text, tool_class, truthy};
use super::pyjson;
use crate::common::Result;
use crate::common::json::Json;
use std::collections::HashMap;

type Uses = HashMap<String, (String, String, String)>;

/// Python `text[start:end]` on characters, negative bounds counting from the end.
fn slice(text: &str, start: i64, end: i64) -> String {
    let chars: Vec<char> = text.chars().collect();
    let length = i64::try_from(chars.len()).unwrap_or(0);
    let clamp = |bound: i64| {
        usize::try_from(if bound < 0 {
            (length + bound).max(0)
        } else {
            bound.min(length)
        })
    };

    let (from, to) = (clamp(start).unwrap_or(0), clamp(end).unwrap_or(0));

    if from >= to {
        String::new()
    } else {
        chars[from..to].iter().collect()
    }
}

fn default_session(path: &str) -> String {
    let base = path.rsplit('/').next().unwrap_or(path);
    let base = base.strip_prefix("rollout-").unwrap_or(base);

    slice(&slice(base, -44, -6), -8, i64::MAX)
}

/// Codex rollout: one call row per token_count event with new usage.
pub fn parse_codex(path: &str) -> Result<Vec<Row>> {
    let (mut rows, mut uses, mut model) = (Vec::<Row>::new(), Uses::new(), String::new());
    let (mut total, mut output) = (None::<String>, 0_i64);
    let mut session = default_session(path);

    for line in lines_of(path)?
        .iter()
        .filter(|line| !line.trim().is_empty())
    {
        let record = Json::parse(line).map_err(|error| format!("{path}: {error}"))?;
        let ts = parse_stamp(record.get("timestamp").as_str().unwrap_or(""));
        let payload = record.get("payload");

        match record.get("type").as_str().unwrap_or("") {
            "session_meta" => {
                if let Some(id) = payload.get("id").as_str() {
                    session = id.chars().take(8).collect();
                }
            }
            "turn_context" => {
                model = payload.get("model").as_str().unwrap_or(&model).to_string();
            }
            "compacted" => {
                let mut row = Row::new(&session, ts, "compact");
                row.bytes = size(payload.get("message"));
                rows.push(row);
            }
            "event_msg" if payload.get("type").as_str() == Some("token_count") => {
                let info = payload.get("info");
                let (last, now) = (info.get("last_token_usage"), info.get("total_token_usage"));
                let now_text =
                    (!matches!(now, Json::Null)).then(|| pyjson::dumps(now, None, false));

                if !truthy(last) || now_text == total {
                    continue;
                }

                total = now_text;
                let call = usage_call(&session, ts, &model, last);
                place_call(&mut rows, call, &mut output);
            }
            "response_item" => item(&mut rows, &mut uses, &mut output, (&session, ts), payload),
            _ => {}
        }
    }

    Ok(rows)
}

fn usage_call(session: &str, ts: f64, model: &str, last: &Json) -> Row {
    let cached = number(last, "cached_input_tokens");
    let mut call = Row::new(session, ts, "call");
    call.model = model.to_string();
    call.input = number(last, "input_tokens") - cached;
    call.cache_read = cached;
    call.output = number(last, "output_tokens");
    call.reasoning = number(last, "reasoning_output_tokens");
    call.name = "text".into();

    call
}

/// The call goes before the tool uses it issued; its bytes are the output text since the last call.
fn place_call(rows: &mut Vec<Row>, mut call: Row, output: &mut i64) {
    let mut at = rows.len();

    while at > 0 && rows[at - 1].kind == "tool_use" {
        at -= 1;
    }

    call.bytes = std::mem::take(output);

    if at < rows.len() {
        call.name.clone_from(&rows[at].name);
    }

    rows.insert(at, call);
}

fn item(
    rows: &mut Vec<Row>,
    uses: &mut Uses,
    output: &mut i64,
    where_: (&str, f64),
    payload: &Json,
) {
    let (session, ts) = where_;
    let kind = payload.get("type").as_str().unwrap_or("");

    match kind {
        "function_call" | "custom_tool_call" | "local_shell_call" => {
            let fallback = if kind == "local_shell_call" {
                "local_shell"
            } else {
                "?"
            };
            let name = payload
                .get("name")
                .as_str()
                .filter(|text| !text.is_empty())
                .unwrap_or(fallback);
            let arguments = first(&[
                payload.get("arguments"),
                payload.get("input"),
                payload.get("action"),
            ]);

            let parsed = match arguments {
                Json::Str(text) => Json::parse(text).unwrap_or_else(|_| {
                    if name == "apply_patch" {
                        Json::Obj(Vec::new())
                    } else {
                        Json::Obj(vec![("command".to_string(), arguments.clone())])
                    }
                }),
                other => other.clone(),
            };

            let (cls, key) = tool_class(name, &parsed);
            let id = payload.get("call_id").as_str().unwrap_or("").to_string();
            uses.insert(id, (name.to_string(), cls.clone(), key.clone()));
            let mut row = Row::new(session, ts, "tool_use");
            (row.name, row.cls, row.key, row.bytes) = (name.to_string(), cls, key, size(arguments));
            rows.push(row);
        }
        "function_call_output" | "custom_tool_call_output" => {
            let id = payload.get("call_id").as_str().unwrap_or("");
            let (name, cls, key) =
                uses.get(id)
                    .cloned()
                    .unwrap_or(("?".into(), String::new(), String::new()));
            let mut row = Row::new(session, ts, "tool_result");
            (row.name, row.cls, row.key, row.bytes) = (name, cls, key, size(payload.get("output")));
            rows.push(row);
        }
        "message"
            if ["user", "developer"].contains(&payload.get("role").as_str().unwrap_or("")) =>
        {
            let role = payload.get("role").as_str().unwrap_or("");
            let text: String = payload
                .get("content")
                .items()
                .iter()
                .map(|part| part.get("text").as_str().unwrap_or(""))
                .collect();
            let mut row = Row::new(
                session,
                ts,
                if role == "user" { "user" } else { "reminder" },
            );
            row.cls = role.to_string();
            row.bytes = size_text(&text);
            rows.push(row);
        }
        "message" | "reasoning" => {
            let parts = first(&[payload.get("content"), payload.get("summary")]);

            for part in parts
                .items()
                .iter()
                .filter(|part| matches!(part, Json::Obj(_)))
            {
                *output += size(part.get("text"));
            }
        }
        _ => {}
    }
}
