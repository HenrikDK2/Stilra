//! Join work requests, worker spans, and confirmed first presentation (services.py).

mod join;

use crate::events::Analyzer;
use crate::extras::glob;
use crate::json::{self, Dict, Style, Value};
use crate::{num, obj};
use std::fs;
use std::io;
use std::path::Path;

/// contract.py `SCHEMA_VERSION` and `CLOCK_DOMAIN`.
const SCHEMA_VERSION: i64 = 1;
const CLOCK_DOMAIN: &str = "linux-clock-monotonic";

/// Python `==` between JSON values (`1 == 1.0`).
fn py_eq(left: &Value, right: &Value) -> bool {
    if left.is_number() && right.is_number() {
        num::cmp(left, right).is_eq()
    } else {
        left == right
    }
}

fn service_kind(kind: &str, component: &str) -> Option<String> {
    if kind == "decode" && component == "wallpaper" {
        return Some("service:image-decode".into());
    }

    kind.starts_with("service:").then(|| kind.to_owned())
}

/// Python `round(x * 1000)` keeping integer arithmetic for integers.
fn micros_to_ns(value: &Value) -> Value {
    match value {
        Value::Int(_) | Value::Big(_) | Value::Bool(_) => num::mul(value, &Value::Int(1000)),
        other => Value::Int(crate::py::round0(other.f() * 1000.0)),
    }
}

/// Python `component_records(trace, component)`.
fn component_records(trace: &Value, component: &str, out: &mut Vec<Value>) {
    let (pid, started) = (&trace["processId"], &trace["processStartTicks"]);

    if !pid.is_int() || !started.is_int() {
        return;
    }

    for event in trace["traceEvents"].items() {
        let Some(kind) = service_kind(event["name"].s(), component) else {
            continue;
        };

        if !py_eq(&event["pid"], pid) {
            continue;
        }

        let mut args = event["args"].clone();
        args.set("component", component);
        args.set("trace_lane", event["tid"].clone());

        let duration = if event.has("dur") {
            event["dur"].clone()
        } else {
            Value::Int(0)
        };
        out.push(obj! {
            "kind" => kind,
            "pid" => pid,
            "process_start_ticks" => started,
            "timestamp_ns" => micros_to_ns(&event["ts"]),
            "uncertainty_ns" => 1000,
            "duration_ns" => micros_to_ns(&duration),
            "args" => args,
        });
    }
}

/// Python `exit_records(tail)`.
fn exit_records(tail: &Value, out: &mut Vec<Value>) {
    let component = tail["source"].s();

    for row in tail["records"].items() {
        let Some(kind) = service_kind(row["kind"].s(), component) else {
            continue;
        };

        let mut args = row["args"].clone();
        args.set("component", component);

        if args.has("lane") {
            let lane = args["lane"].clone();
            args.set("trace_lane", lane);
        }

        let mut record = row.clone();
        record.set("kind", kind);
        record.set("args", args);
        out.push(record);
    }
}

/// Python `presented_records(frames)`.
fn presented_records(frames: &[Value], out: &mut Vec<Value>) {
    for frame in frames {
        let stamp = &frame["presented_ns"];

        if stamp.is_null() {
            continue;
        }

        for surface in frame["surfaces"].items() {
            if surface["owner_pid"].truthy() && surface["first_visible"] == Value::Bool(true) {
                out.push(obj! {
                    "kind" => "surface-presented",
                    "timestamp_ns" => stamp,
                    "uncertainty_ns" => 0,
                    "frame_id" => &surface["frame_id"],
                    "output_id" => &surface["output_id"],
                    "args" => surface,
                });
            }
        }
    }
}

// TODO dedupe: evidence::read_sidecar (contract.py `read_sidecar`).
fn read_sidecar(path: &Path, capture_id: &Value, boot_id: &Value) -> Option<Value> {
    let document = json::parse(&fs::read(path).ok()?).ok()?;
    document.as_dict()?;

    if !matches!(document["schema_version"], Value::Int(SCHEMA_VERSION)) {
        return None;
    }

    let expected = [
        ("clock_domain", Value::from(CLOCK_DOMAIN)),
        ("capture_id", capture_id.clone()),
        ("boot_id", boot_id.clone()),
    ];

    if expected
        .iter()
        .any(|(key, wanted)| !wanted.truthy() || !py_eq(&document[*key], wanted))
    {
        return None;
    }

    let valid = document["source"].as_str().is_some()
        && document["coverage"].as_dict().is_some()
        && matches!(document["records"], Value::List(_));

    valid.then_some(document)
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|char| char.is_ascii_digit())
}

/// Writes `services.evidence.json`.
pub fn write_service_evidence(
    directory: &Path,
    _events: &Analyzer,
    capture: &Value,
    _session: &Value,
    coverage: &Value,
    frames: &[Value],
) -> io::Result<()> {
    let mut envelope = Dict::new();

    for key in ["capture_id", "boot_id", "clock_domain", "schema_version"] {
        envelope.insert(key, capture[key].clone());
    }

    if !envelope.values().all(Value::truthy) {
        return Ok(());
    }

    let mut stages = Vec::new();

    for path in glob(directory, ".trace.json") {
        let file = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");

        if coverage[file]["status"].s() == "unavailable" {
            continue;
        }

        let name = file.strip_suffix(".trace.json").unwrap_or(file);
        let (base, suffix) = name.rsplit_once('-').unwrap_or(("", name));
        let component = if digits(suffix) { base } else { name };
        component_records(&json::parse(&fs::read(&path)?)?, component, &mut stages);
    }

    for path in glob(directory, ".evidence.json") {
        let file = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        let stem = file.strip_suffix(".evidence.json").unwrap_or(file);

        if !digits(stem.rsplit('-').next().unwrap_or("")) {
            continue;
        }

        let tail = read_sidecar(&path, &capture["capture_id"], &capture["boot_id"]);

        if let Some(tail) = tail.filter(|tail| !tail["exit_ns"].is_null()) {
            exit_records(&tail, &mut stages);
        }
    }

    presented_records(frames, &mut stages);
    let (mut records, joins) = join::analyze(stages);

    for row in joins {
        let (origin, target) = (&row["origin"], &row["target"]);
        records.push(obj! {
            "kind" => "service-latency",
            "timestamp_ns" => &origin["timestamp_ns"],
            "duration_ns" => &row["latency_ns"],
            "uncertainty_ns" => num::add(&origin["uncertainty_ns"], &target["uncertainty_ns"]),
            "pid" => &origin["pid"],
            "process_start_ticks" => &origin["process_start_ticks"],
            "frame_id" => &target["frame_id"],
            "output_id" => &target["output_id"],
            "args" => obj! { "origin" => origin, "target" => target },
        });
    }

    envelope.insert("source", "services");
    envelope.insert(
        "coverage",
        obj! {
            "services" => obj! {
                "status" => "partial",
                "reason" => "observed stages only",
                "loss" => obj! {},
            },
        },
    );
    envelope.insert("records", records);
    let mut text = json::dumps(&Value::Dict(envelope), Style::Spaced);
    text.push('\n');
    fs::write(directory.join("services.evidence.json"), text)
}
