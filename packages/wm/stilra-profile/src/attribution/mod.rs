//! Attribute timed work from compositor events and presented surface commits (attribution.py,
//! frame_evidence.py).

mod commits;
mod links;

use crate::analysis::{Groups, Source, distribution};
use crate::events::{Analyzer, Events};
use crate::evidence::{CLOCK_DOMAIN, SCHEMA_VERSION, unavailable};
use crate::json::{self, Dict, Style, Value};
use crate::num::cmp;
use crate::{obj, py};
use links::{INPUT_KINDS, analyze_frames};
use std::fs;
use std::io;
use std::path::Path;

/// frame_evidence.FRAME_ANALYZER kinds.
pub const FRAME_KINDS: &[&str] = &[
    INPUT_KINDS[0].0,
    INPUT_KINDS[1].0,
    INPUT_KINDS[2].0,
    "key-delivery-surface",
    "pointer-delivery-surface",
    "client-commit",
    "buffer-ready",
    "surface-applied",
    "surface-queued",
    "surface-superseded",
    "surface-xwayland",
];

fn last(rows: Vec<Value>, count: usize) -> Vec<Value> {
    let skip = rows.len().saturating_sub(count);
    rows.into_iter().skip(skip).collect()
}

/// Distributions by a grouping value, sorted by that value; keys are `str(value)`.
fn by_token<'a>(groups: Groups<'a>, mut each: impl FnMut(&[&'a Value]) -> Value) -> Value {
    let mut rows = groups.rows;
    rows.sort_by(|a, b| cmp(a.0, b.0));

    Value::Dict(
        rows.iter()
            .map(|(token, events)| (py::str_of(token), each(events)))
            .collect(),
    )
}

pub fn summarize_attribution(events: &Events, frames: &[Value]) -> Value {
    let analysis = analyze_frames(events, frames, None);
    let keyboard: Vec<&Value> = analysis
        .inputs
        .iter()
        .filter(|row| row["kind"].s() == "key")
        .collect();
    let links: Vec<&Value> = keyboard
        .into_iter()
        .filter(|row| !row["frame"].is_null())
        .collect();
    let mut wake = Groups::new();
    let mut capture = Groups::new();

    for event in events.get("event-handler") {
        if event.has("dur") {
            wake.push(&event["args"]["arg0"], event);
        }
    }

    for event in events.get("capture-frame") {
        capture.push(&event["args"]["arg0"], event);
    }

    let wake = by_token(wake, |events| {
        distribution(
            events
                .iter()
                .map(|event| Value::Int(py::round0(event["dur"].f() * 1000.0))),
        )
    });
    let capture = by_token(capture, |events| {
        obj! {
            "copy_ns" => distribution(events.iter().map(|event| event["args"]["arg2"].clone())),
            "worker_ns" => distribution(events.iter().map(|event| event["args"]["arg3"].clone())),
        }
    });
    let sub = |row: &Value, end: &str, start: &str| crate::num::sub(&row[end], &row[start]);
    let input_to_dispatch = links
        .iter()
        .filter(|row| {
            !row["input_ns"].is_null() && crate::num::ge(&row["dispatch_ns"], &row["input_ns"])
        })
        .map(|row| sub(row, "dispatch_ns", "input_ns"));
    let presented = links.iter().filter(|row| !row["presented_ns"].is_null());
    let misses: Vec<Value> = analysis
        .inputs
        .iter()
        .filter(|row| {
            matches!(
                row["status"].s(),
                "missed-deadline" | "no-response" | "not-presented"
            )
        })
        .cloned()
        .collect();

    obj! {
        "keyboard_input" => obj! {
            "basis" => "inferred from the next same-surface commit within 250 ms of delivery",
            "rendered_candidates" => links.len(),
            "input_to_dispatch_ns" => distribution(input_to_dispatch),
            "delivery_to_commit_ns" => distribution(
                links.iter().map(|row| sub(row, "commit_ns", "delivery_ns")),
            ),
            "dispatch_to_present_ns" => distribution(
                presented.map(|row| sub(row, "presented_ns", "dispatch_ns")),
            ),
            "latest_candidates" => last(links.iter().map(|row| (*row).clone()).collect(), 20),
        },
        "input_response" => obj! {
            "basis" => "delivery linked by dispatch timestamp, response inferred from next same-surface commit within 250 ms, presentation requires feedback",
            "status_counts" => analysis.status_counts,
            "stages" => analysis.stages,
            "latest_misses" => last(misses, 20),
        },
        "surface_generations" => analysis.generations,
        "wake_handler_ns_by_poll_token" => wake,
        "capture_ns_by_stream" => capture,
    }
}

/// Python `write_evidence`: contract records for captures carrying a known boot and capture ID.
fn write_evidence(
    directory: &Path,
    events: &dyn Source,
    frames: &[Value],
    capture: &Value,
    coverage: Value,
) -> io::Result<()> {
    if !capture["boot_id"].truthy() || !capture["capture_id"].truthy() {
        return Ok(());
    }

    let pid = if capture.has("wm_pid") {
        &capture["wm_pid"]
    } else {
        &capture["pid"]
    };
    let process: Vec<(&str, &Value)> = [
        ("pid", pid),
        ("process_start_ticks", &capture["process_start_ticks"]),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_null())
    .collect();
    let record = |kind: &str, stamp: &Value| {
        let mut record = Dict::new();
        record.insert("kind", kind);
        record.insert("timestamp_ns", stamp.clone());
        record.insert("uncertainty_ns", 0);

        for (field, value) in &process {
            record.insert(*field, (*value).clone());
        }

        record
    };

    let analysis = analyze_frames(events, frames, Some(&coverage));
    let mut records = Vec::new();

    for row in analysis.inputs {
        let mut entry = record("input-response", &row["dispatch_ns"]);
        entry.insert("input_id", row["input_id"].clone());
        entry.insert("frame_id", row["frame"].clone());
        entry.insert("output_id", row["output_id"].clone());
        entry.insert("args", row);
        records.push(Value::Dict(entry));
    }

    for frame in frames
        .iter()
        .filter(|frame| !frame["presented_ns"].is_null())
    {
        for surface in frame["surfaces"].items() {
            let mut entry = record("surface-presented", &frame["presented_ns"]);
            entry.insert("frame_id", frame["frame"].clone());
            entry.insert("output_id", surface["output_id"].clone());
            let mut args = surface.clone();
            args.set("presentation_basis", frame["presentation_basis"].clone());
            entry.insert("args", args);
            records.push(Value::Dict(entry));
        }
    }

    let sidecar = obj! {
        "schema_version" => SCHEMA_VERSION,
        "clock_domain" => CLOCK_DOMAIN,
        "boot_id" => &capture["boot_id"],
        "capture_id" => &capture["capture_id"],
        "source" => "frames",
        "coverage" => coverage,
        "records" => records,
    };

    let mut text = json::dumps(&sidecar, Style::Spaced);
    text.push('\n');
    fs::write(directory.join("frames.evidence.json"), text)
}

/// frame_evidence.collect_frame_evidence: writes `frames.evidence.json`.
pub fn collect_frame_evidence(
    directory: &Path,
    events: &Analyzer,
    capture: &Value,
    _session: &Value,
    coverage: &Value,
    frames: &[Value],
) -> io::Result<()> {
    let source = &coverage["frames"];

    let presentation = if frames.iter().any(|frame| !frame["presented_ns"].is_null()) {
        source.clone()
    } else {
        unavailable("presentation feedback unavailable", "unavailable")
    };
    let coverage = obj! { "input" => source, "commits" => source, "presentation" => presentation };

    write_evidence(directory, events, frames, capture, coverage)
}
