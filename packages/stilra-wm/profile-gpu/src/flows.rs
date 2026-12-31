//! Perfetto flow arrows commit -> apply -> compose for the merged `trace.json`.
//!
//! A client commit is `client-commit` (arg0 surface); the compositor stamps its wire time into the
//! matching `surface-applied` (arg2), which is the join key. The frame is the first matching `frame-surface` and `output-frame`
//! at or after the apply, the one that composed it. Flow ids are 1-based per commit; at most
//! `LIMIT` commits are drawn (evenly thinned) so a 2000 commits/s capture keeps trace.json small.

use crate::analysis::{Key, key};
use crate::events::Events;
use crate::events::stamp;
use crate::json::{Dict, Value};
use std::collections::HashMap;

const LIMIT: usize = 4000;
const CATEGORY: &str = "commit-flow";

/// Argument `index` of an event, 0 when absent.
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

    let frames: HashMap<_, _> = named("output-frame")
        .into_iter()
        .map(|frame| ((arg(frame, 0), arg(frame, 1)), frame))
        .collect();
    let mut membership: HashMap<_, Vec<&Value>> = HashMap::new();
    for member in named("frame-surface") {
        if let Some(frame) = frames.get(&(arg(member, 0), arg(member, 1))) {
            membership
                .entry((arg(member, 2), arg(member, 3)))
                .or_default()
                .push(frame);
        }
    }

    for matches in membership.values_mut() {
        matches.sort_unstable_by_key(|event| stamp(event));
    }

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

    for (index, event) in applied.iter().enumerate() {
        let commit = commits[&(arg(event, 0), arg(event, 2))];
        let at = stamp(event);

        let frame = membership
            .get(&(arg(event, 0), arg(event, 1)))
            .and_then(|rows| rows.get(rows.partition_point(|frame| stamp(frame) < at)));
        out.push(flow("commit", index + 1, "s", false, commit));

        if let Some(frame) = frame {
            out.push(flow("commit", index + 1, "t", false, event));
            out.push(flow("commit", index + 1, "f", true, frame));
        } else {
            out.push(flow("commit", index + 1, "f", true, event));
        }
    }

    out
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn flow_requires_matching_surface_generation_and_output() {
    let mut events = Events::default();
    events.push(
        "client-commit",
        crate::obj! {"ts"=>1,"args"=>crate::obj!{"arg0"=>7}}.into(),
    );
    for (name, ts, a, b, c, d) in [
        ("surface-applied", 2, 7, 5, 1000, 0),
        ("output-frame", 3, 1, 1, 0, 0),
        ("frame-surface", 4, 2, 2, 7, 5),
        ("output-frame", 5, 2, 2, 0, 0),
    ] {
        events.push("flow",crate::obj!{"name"=>name,"ts"=>ts,"args"=>crate::obj!{"arg0"=>a,"arg1"=>b,"arg2"=>c,"arg3"=>d}}.into());
    }

    assert_eq!(commit_flows(&events).last().unwrap()["ts"].i(), 5);
}
