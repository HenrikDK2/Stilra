//! Perfetto flow arrows commit -> apply -> compose for the merged `trace.json`.
//!
//! A client commit is `client-commit` (arg0 surface); the compositor stamps its wire time into the
//! matching `surface-applied` (arg2), which is the join key. The frame is the first `output-frame`
//! at or after the apply, the one that composed it. Flow ids are 1-based per commit; at most
//! `LIMIT` commits are drawn (evenly thinned) so a 2000 commits/s capture keeps trace.json small.

use crate::analysis::{Key, key};
use crate::events::Events;
use crate::json::{Dict, Value};
use crate::trace::stamp;
use std::collections::HashMap;

const LIMIT: usize = 4000;
const CATEGORY: &str = "commit-flow";

/// Python `event.get("args", {}).get(f"arg{index}", 0) or 0`.
fn arg(event: &Value, index: usize) -> Key {
    let value = &event["args"][format!("arg{index}").as_str()];
    key(if value.truthy() {
        value
    } else {
        &Value::Int(0)
    })
}

fn flow(name: &str, id: usize, phase: &str, end: bool, at: &Value) -> Value {
    let mut row = Dict::with_capacity(7);
    row.insert("cat", CATEGORY);
    row.insert("name", name);
    row.insert("id", id);
    row.insert("ph", phase);

    if end {
        row.insert("bp", "e");
    }

    for field in ["ts", "pid", "tid"] {
        row.insert(field, at[field].clone());
    }

    Value::Dict(row)
}

pub fn commit_flows(events: &Events) -> Vec<Value> {
    let mut commits: HashMap<(Key, Key), &Value> = HashMap::new();

    for event in events.get("client-commit") {
        commits.insert((arg(event, 0), key(&Value::Int(stamp(event)))), event);
    }

    let flow_events = events.get("flow");
    let named = |name: &str| {
        let mut rows: Vec<&Value> = flow_events
            .iter()
            .map(|event| &**event)
            .filter(|event| event["name"].s() == name)
            .collect();
        // perf-ok: stable order matters (ties keep input order)
        rows.sort_by_key(|event| stamp(event));
        rows
    };

    let frames = named("output-frame");
    let mut applied: Vec<&Value> = named("surface-applied")
        .into_iter()
        .filter(|event| commits.contains_key(&(arg(event, 0), arg(event, 2))))
        .collect();

    if applied.len() > LIMIT {
        let step = applied.len() as f64 / LIMIT as f64;
        applied = (0..LIMIT)
            .map(|index| applied[(index as f64 * step) as usize])
            .collect();
    }

    let mut out = Vec::new();
    let base = applied.len();
    let superseded = flow_events
        .iter()
        .filter(|event| event["name"].s() == "surface-superseded");

    // A cached sync-subsurface commit replaced before it applied: old commit -> replacing commit.
    for (offset, event) in superseded.take(LIMIT).enumerate() {
        let old = commits.get(&(arg(event, 0), arg(event, 1)));
        let new = commits.get(&(arg(event, 0), arg(event, 2)));

        if let (Some(old), Some(new)) = (old, new)
            && old.truthy()
            && new.truthy()
        {
            out.push(flow("superseded", base + offset + 1, "s", false, old));
            out.push(flow("superseded", base + offset + 1, "f", true, new));
        }
    }

    let starts: Vec<i64> = frames.iter().map(|frame| stamp(frame)).collect();
    let mut cursor = 0;

    for (index, event) in applied.iter().enumerate() {
        let commit = commits[&(arg(event, 0), arg(event, 2))];
        let at = stamp(event);

        while cursor < starts.len() && starts[cursor] < at {
            cursor += 1;
        }

        out.push(flow("commit", index + 1, "s", false, commit));

        if cursor < frames.len() {
            out.push(flow("commit", index + 1, "t", false, event));
            out.push(flow("commit", index + 1, "f", true, frames[cursor]));
        } else {
            out.push(flow("commit", index + 1, "f", true, event));
        }
    }

    out
}
