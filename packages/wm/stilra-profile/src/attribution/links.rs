//! Input → delivery → commit → presentation links (attribution.py `input_links` and helpers).

use super::commits::{commit_index, presented_commits};
use crate::analysis::{Key, Source, distribution, generations, key};
use crate::evidence::complete;
use crate::json::{Dict, Value};
use crate::num::{self, cmp};
use crate::trace::stamp;
use std::collections::HashMap;

pub const RESPONSE_NS: i64 = 250_000_000;
/// Python `INPUT_KINDS`.
pub const INPUT_KINDS: [(&str, &str); 3] = [
    ("key-dispatch", "key"),
    ("pointer-button-dispatch", "button"),
    ("pointer-dispatch", "motion"),
];
const INPUT_STAGES: [(&str, &str, &str); 8] = [
    ("input_to_dispatch_ns", "input_ns", "dispatch_ns"),
    ("dispatch_to_delivery_ns", "dispatch_ns", "delivery_ns"),
    ("delivery_to_commit_ns", "delivery_ns", "commit_ns"),
    ("commit_to_ready_ns", "commit_ns", "ready_ns"),
    ("commit_to_apply_ns", "commit_ns", "applied_ns"),
    ("apply_to_present_ns", "applied_ns", "presented_ns"),
    ("dispatch_to_present_ns", "dispatch_ns", "presented_ns"),
    ("input_to_present_ns", "input_ns", "presented_ns"),
];

/// Python `absent`: `status` only when every capability's coverage window is complete and
/// spans `[start, end]`, else `"unknown"`.
fn absent(
    coverage: Option<&Value>,
    start: i64,
    end: i64,
    capabilities: &[&str],
    status: &str,
) -> Value {
    let covered = |capability: &&str| {
        let window = coverage.map_or(&crate::json::NULL, |coverage| &coverage[*capability]);
        let int = |value: &Value| matches!(value, Value::Int(_) | Value::Big(_) | Value::Bool(_));
        let (lower, upper) = (&window["start_ns"], &window["end_ns"]);

        complete(window)
            && int(lower)
            && int(upper)
            && lower
                .as_i128()
                .is_some_and(|lower| lower <= i128::from(start))
            && upper.as_i128().is_some_and(|upper| upper > i128::from(end))
    };

    Value::from(if capabilities.iter().all(covered) {
        status
    } else {
        "unknown"
    })
}

fn dispatch_rows(
    events: &dyn Source,
    coverage: Option<&Value>,
) -> (Vec<Dict>, HashMap<i64, usize>) {
    let mut rows: Vec<Dict> = Vec::new();
    let mut index = HashMap::new();

    for (name, kind) in INPUT_KINDS {
        for event in events.bucket(name) {
            let args = &event["args"];

            if !(if kind == "motion" {
                &args["arg1"]
            } else {
                &args["arg2"]
            })
            .truthy()
            {
                continue;
            }

            let dispatch = stamp(event);
            let mut row = Dict::with_capacity(20);
            row.insert("input_id", dispatch);
            row.insert("kind", kind);
            row.insert(
                "key",
                if kind == "motion" {
                    Value::Null
                } else {
                    args["arg1"].clone()
                },
            );

            let input = if args["arg3"]
                .as_i64()
                .is_some_and(|source| source > 0 && source <= dispatch)
            {
                args["arg3"].clone()
            } else {
                Value::Null
            };
            row.insert("input_ns", input);
            row.insert("dispatch_ns", dispatch);

            for field in [
                "surface_id",
                "delivery_ns",
                "commit_ns",
                "applied_ns",
                "ready_ns",
                "presented_ns",
            ] {
                row.insert(field, Value::Null);
            }

            row.insert(
                "status",
                absent(
                    coverage,
                    dispatch,
                    dispatch + RESPONSE_NS,
                    &["input"],
                    "no-client-delivery",
                ),
            );

            match index.get(&dispatch) {
                Some(&slot) => rows[slot] = row,
                None => {
                    index.insert(dispatch, rows.len());
                    rows.push(row);
                }
            }
        }
    }

    (rows, index)
}

fn response_status(frame: &Value) -> &'static str {
    if frame["missed_vblank"].truthy() {
        "missed-deadline"
    } else if !frame["presented_ns"].is_null() {
        "presented"
    } else if !frame["composited_ns"].is_null() {
        "composited"
    } else {
        "rendered-unconfirmed"
    }
}

fn input_links(events: &dyn Source, frames: &[Value], coverage: Option<&Value>) -> Vec<Value> {
    let (mut rows, by_dispatch) = dispatch_rows(events, coverage);
    let index = commit_index(events);
    let presented = presented_commits(frames);
    let mut candidates: HashMap<(Key, i64), usize> = HashMap::new();
    let mut deliveries: Vec<&Value> = events
        .bucket("key-delivery-surface")
        .iter()
        .chain(events.bucket("pointer-delivery-surface"))
        .map(|event| &**event)
        .collect();
    deliveries.sort_by_key(|event| stamp(event));

    for event in deliveries {
        let args = &event["args"];
        let surface = &args["arg0"];
        let Some(&slot) = args["arg3"]
            .as_i64()
            .and_then(|dispatch| by_dispatch.get(&dispatch))
        else {
            continue;
        };

        if !surface.truthy()
            || rows[slot]
                .get("delivery_ns")
                .is_some_and(|value| !value.is_null())
        {
            continue;
        }

        let delivered = stamp(event);
        let deadline = delivered + RESPONSE_NS;
        let received = index
            .commits
            .get(&key(surface))
            .map_or(&[][..], Vec::as_slice);
        let next = received.partition_point(|&time| time <= delivered);
        rows[slot].insert("surface_id", surface.clone());
        rows[slot].insert("delivery_ns", delivered);

        if next == received.len() || received[next] > deadline {
            rows[slot].insert(
                "status",
                absent(
                    coverage,
                    delivered,
                    deadline,
                    &["input", "commits"],
                    "no-response",
                ),
            );
            continue;
        }

        if let Some(previous) = candidates.insert((key(surface), received[next]), slot) {
            rows[previous].insert("status", "coalesced-candidate");
        }
    }

    for ((surface, receipt), slot) in candidates {
        let identity = (surface, Key::Int(i128::from(receipt)));
        let row = &mut rows[slot];
        row.insert("join_basis", "next-same-surface-within-250ms");
        row.insert("commit_ns", receipt);
        row.insert(
            "applied_ns",
            Value::from(index.applied.get(&identity).copied()),
        );
        row.insert("ready_ns", Value::from(index.ready.get(&identity).copied()));

        let Some((_, frame, surface)) = presented.get(&identity) else {
            let end = row.get("delivery_ns").map_or(0, Value::i) + RESPONSE_NS;
            row.insert(
                "status",
                absent(coverage, receipt, end, &["presentation"], "not-presented"),
            );
            continue;
        };

        row.insert("applied_ns", surface["commit_applied_ns"].clone());
        row.insert("presented_ns", frame["presented_ns"].clone());
        row.insert("composited_ns", frame["composited_ns"].clone());
        row.insert("app_id", surface["app_id"].clone());
        row.insert("output", frame["output"].clone());
        row.insert("output_id", surface["output_id"].clone());
        row.insert("frame", frame["frame"].clone());
        row.insert("target_vblank_ns", frame["target_vblank_ns"].clone());
        row.insert("primary_cause", frame["primary_cause"].clone());
        row.insert("presentation_basis", frame["presentation_basis"].clone());
        row.insert("status", response_status(frame));
    }

    rows.sort_by_key(|row| row.get("dispatch_ns").map_or(0, Value::i));

    rows.into_iter().map(Value::Dict).collect()
}

fn input_statistics(rows: &[Value]) -> (Value, Value) {
    let mut stages = Dict::new();

    for (name, start, end) in INPUT_STAGES {
        let mut measured: Vec<(Value, &Value)> = rows
            .iter()
            .filter(|row| {
                !row[start].is_null() && !row[end].is_null() && num::ge(&row[end], &row[start])
            })
            .map(|row| (num::sub(&row[end], &row[start]), row))
            .collect();
        let timings = distribution(measured.iter().map(|(ns, _)| ns.clone()));

        let mut stage = match timings {
            Value::Dict(dict) => dict,
            _ => ["samples", "p50", "p95", "p99", "max"]
                .iter()
                .map(|field| {
                    (
                        (*field).to_owned(),
                        if *field == "samples" {
                            Value::Int(0)
                        } else {
                            Value::Null
                        },
                    )
                })
                .collect(),
        };

        measured.sort_by(|a, b| cmp(&b.0, &a.0));
        let outliers: Vec<Value> = measured
            .into_iter()
            .take(3)
            .map(|(ns, row)| {
                let mut row = row.clone();
                row.set("duration_ns", ns);
                row
            })
            .collect();
        stage.insert("outliers", outliers);
        stages.insert(name, stage);
    }

    let mut counts = Dict::new();

    for row in rows {
        let status = crate::analysis::json_key(&row["status"]);
        let count = counts.get(&status).map_or(0, Value::i);
        counts.insert(status, count + 1);
    }

    (Value::Dict(counts), Value::Dict(stages))
}

/// Python `analyze_frames`: observed responses; negative outcomes require complete coverage.
pub struct Analysis {
    pub inputs: Vec<Value>,
    pub generations: Value,
    pub status_counts: Value,
    pub stages: Value,
}

pub fn analyze_frames(events: &dyn Source, frames: &[Value], coverage: Option<&Value>) -> Analysis {
    let inputs = input_links(events, frames, coverage);
    let (status_counts, stages) = input_statistics(&inputs);

    Analysis {
        generations: generations(events, frames),
        inputs,
        status_counts,
        stages,
    }
}
