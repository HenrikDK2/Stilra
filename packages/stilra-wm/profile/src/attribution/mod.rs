//! Attribute timed work from compositor events and presented surface commits.

mod commits;
pub(crate) mod links;

use crate::analysis::Source;
use crate::events::Analyzer;
use crate::evidence::{CLOCK_DOMAIN, SCHEMA_VERSION, unavailable};
use crate::json::{self, Dict, Style, Value};
use crate::obj;
use links::{INPUT_KINDS, analyze_frames};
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
    crate::report::atomic(directory, "frames.evidence.json", text.as_bytes())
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
