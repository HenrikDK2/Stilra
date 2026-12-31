//! Evidence sidecars and the inferred frame / input windows `capture_stacks` adds.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use crate::analysis::{frame_time, missed_time};
use crate::events::Analyzer;
use crate::evidence::validate_envelope;
use crate::json::{self, Dict, Value};
use crate::num;
use crate::obj;
use crate::py::round0;
use crate::tally::{Ordered, key_of};
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::Path;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod sidecars_tests;

fn read_sidecar(path: &Path, capture_id: &Value, boot_id: &Value) -> Result<Value, String> {
    let shown = path.display();
    let bytes =
        std::fs::read(path).map_err(|error| crate::perf::os_error(&error, path.as_os_str()))?;
    let document = json::parse(&bytes).map_err(|error| error.to_string())?;

    validate_envelope(&document, capture_id, boot_id, Value::eq)
        .map_err(|reason| format!("{shown}: {reason}"))?;

    Ok(document)
}

/// Records of every compatible `*.evidence.json` but ours, and the rejected files with reasons.
pub fn sidecars(
    directory: &Path,
    capture_id: &Value,
    boot_id: &Value,
) -> io::Result<(Vec<Value>, Dict)> {
    let mut names: Vec<String> = std::fs::read_dir(directory)?
        .collect::<io::Result<Vec<_>>>()?
        .into_iter()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| {
            name.ends_with(".evidence.json")
                && !matches!(
                    name.as_str(),
                    "frames.evidence.json" | "services.evidence.json" | "stacks.evidence.json"
                )
        })
        .collect();
    names.sort_unstable();
    let mut records = Vec::new();
    let mut rejected = Dict::new();

    for name in names {
        match read_sidecar(&directory.join(&name), capture_id, boot_id) {
            Ok(document)
                if name == "collector.evidence.json" && document["source"].s() == "collector" => {}
            Ok(document) => records.extend(document["records"].items().iter().cloned()),
            Err(error) => rejected.insert(name, error),
        }
    }

    Ok((records, rejected))
}

/// The wm `(pid, process_start_ticks)` the inferred windows belong to.
pub fn owner(capture: &Value, status: &Value) -> Dict {
    let wm_pid = match &capture["wm_pid"] {
        Value::Str(text) => text.trim().parse().unwrap_or(0),
        Value::Float(number) => number.trunc() as i64,
        other => other.i(),
    };

    let ticks = &capture["process_start_ticks"];

    let ticks = if ticks.truthy() {
        ticks.clone()
    } else {
        status["before"][wm_pid.to_string().as_str()]["start"].clone()
    };
    let mut owner = Dict::new();
    owner.insert("pid", wm_pid);
    owner.insert("process_start_ticks", ticks);

    owner
}

fn or<'a>(left: &'a Value, right: &'a Value) -> &'a Value {
    if left.truthy() { left } else { right }
}

fn window(
    owner: &Dict,
    kind: &str,
    frame: &Value,
    start: &Value,
    finish: &Value,
    args: Value,
) -> Option<Value> {
    if start.is_null() || finish.is_null() || num::cmp(start, finish) != std::cmp::Ordering::Less {
        return None;
    }

    let mut row = owner.clone();
    row.insert("kind", kind);
    row.insert("frame_id", frame.clone());
    row.insert("timestamp_ns", start.clone());
    row.insert("duration_ns", num::sub(finish, start));
    row.insert("args", args);
    Some(Value::Dict(row))
}

/// `stack-frame-window` records for the 20 worst frames.
pub fn frame_windows(owner: &Dict, frames: &[Value]) -> Vec<Value> {
    let mut worst: Vec<(Value, &Value)> = frames
        .iter()
        .map(|frame| {
            let (spent, missed) = (frame_time(frame), missed_time(frame));
            (
                num::max([&spent, &missed]).cloned().unwrap_or_default(),
                frame,
            )
        })
        .collect();
    // perf-ok: stable order matters (ties keep input order)
    worst.sort_by(|left, right| num::cmp(&right.0, &left.0));

    worst
        .iter()
        .filter_map(|(_, frame)| {
            let start = or(&frame["repaint_wake_ns"], &frame["compose_start_ns"]);
            let finish = or(&frame["presented_ns"], &frame["compose_end_ns"]);
            let args = obj! { "output" => &frame["output"], "cause" => &frame["miss_reason"] };
            window(
                owner,
                "stack-frame-window",
                &frame["frame"],
                start,
                finish,
                args,
            )
        })
        .collect()
}

/// `stack-input-window` records for the last 20 inferred inputs.
pub fn input_windows(owner: &Dict, events: &Analyzer, frames: &[Value]) -> Vec<Value> {
    let rows = input_links(events, frames);

    rows[rows.len().saturating_sub(20)..]
        .iter()
        .filter_map(|row| {
            let start = or(&row.input_ns, &row.dispatch_ns);
            let basis = if row.keyboard {
                "inferred keyboard candidate"
            } else {
                "inferred pointer candidate"
            };

            let args = obj! { "output" => &row.output, "basis" => basis };
            window(
                owner,
                "stack-input-window",
                &row.frame,
                start,
                &row.presented_ns,
                args,
            )
        })
        .collect()
}

/// The `attribution.input_links` row members `capture_stacks` reads.
#[derive(Default)]
struct Link {
    keyboard: bool,
    input_ns: Value,
    dispatch_ns: Value,
    delivered: bool,
    presented_ns: Value,
    frame: Value,
    output: Value,
}

// Preserve integer microseconds exactly.
fn stamp(event: &Value) -> i64 {
    match &event["ts"] {
        Value::Int(number) => number.saturating_mul(1000),
        other => round0(other.f() * 1000.0),
    }
}

// Stack windows retain their timestamp and identity rules and composited-time fallback.
fn input_links(events: &Analyzer, frames: &[Value]) -> Vec<Link> {
    const RESPONSE_NS: i64 = 250_000_000;
    let mut rows: BTreeMap<i64, Link> = BTreeMap::new();
    let mut ambiguous = std::collections::HashSet::new();

    for (name, motion, key) in [
        ("key-dispatch", false, true),
        ("pointer-button-dispatch", false, false),
        ("pointer-dispatch", true, false),
    ] {
        for event in events.get(name) {
            let args = &event["args"];

            if !(if motion { &args["arg1"] } else { &args["arg2"] }).truthy() {
                continue;
            }

            let dispatch = stamp(event);
            if rows.remove(&dispatch).is_some() || ambiguous.contains(&dispatch) {
                ambiguous.insert(dispatch);
                continue;
            }

            let input = if args["arg3"]
                .as_i64()
                .is_some_and(|time| time > 0 && time <= dispatch)
            {
                args["arg3"].clone()
            } else {
                Value::Null
            };
            rows.insert(
                dispatch,
                Link {
                    keyboard: key,
                    input_ns: input,
                    dispatch_ns: dispatch.into(),
                    ..Link::default()
                },
            );
        }
    }

    let mut commits: HashMap<String, Vec<i64>> = HashMap::new();

    for event in events.get("client-commit") {
        commits
            .entry(key_of(&event["args"]["arg0"]))
            .or_default()
            .push(stamp(event));
    }

    for times in commits.values_mut() {
        times.sort_unstable();
        times.dedup();
    }

    let presented = presented_commits(frames);
    let mut deliveries: Vec<&Value> = events
        .get("key-delivery-surface")
        .iter()
        .chain(events.get("pointer-delivery-surface"))
        .map(|event| &**event)
        .collect();
    // perf-ok: stable order matters (ties keep input order)
    deliveries.sort_by_key(|event| stamp(event));
    let mut candidates: Ordered<i64> = Ordered::new();

    for event in deliveries {
        let args = &event["args"];
        let Some(dispatch) = args["arg3"].as_i64() else {
            continue;
        };

        if !args["arg0"].truthy() || rows.get(&dispatch).is_none_or(|row| row.delivered) {
            continue;
        }

        let delivered = stamp(event);
        let received = commits
            .get(&key_of(&args["arg0"]))
            .map_or(&[][..], Vec::as_slice);
        let index = received.partition_point(|time| *time <= delivered);

        if let Some(row) = rows.get_mut(&dispatch) {
            row.delivered = true;
        }

        if index == received.len() || received[index] > delivered.saturating_add(RESPONSE_NS) {
            continue;
        }

        candidates.insert(crate::list![&args["arg0"], received[index]], dispatch);
    }

    for (identity, dispatch) in candidates.iter() {
        let (Some(presentation), Some(row)) = (presented.get(identity), rows.get_mut(dispatch))
        else {
            continue;
        };
        let (time, frame) = presentation;
        row.presented_ns = time.clone();
        row.output = frame["output"].clone();
        row.frame = frame["frame"].clone();
    }

    rows.into_values().collect()
}

// Stack windows use ordered JSON identities; attribution normalizes typed keys.
fn presented_commits(frames: &[Value]) -> Ordered<(Value, &Value)> {
    let mut presented: Ordered<(Value, &Value)> = Ordered::new();

    for frame in frames {
        for surface in frame["surfaces"].items() {
            let receipt = &surface["commit_received_ns"];
            let time = or(&frame["presented_ns"], &frame["composited_ns"]);
            let applied = &surface["commit_applied_ns"];

            if receipt.is_null() {
                continue;
            }

            if applied.is_null() || (!time.is_null() && num::cmp(time, applied).is_lt()) {
                continue;
            }

            let identity = crate::list![&surface["surface_id"], receipt];
            let old = presented
                .get(&identity)
                .map(|(old, _)| old.clone())
                .unwrap_or_default();

            if !old.is_null() && (time.is_null() || num::cmp(time, &old).is_ge()) {
                continue;
            }

            presented.insert(identity, (time.clone(), frame));
        }
    }

    presented
}
