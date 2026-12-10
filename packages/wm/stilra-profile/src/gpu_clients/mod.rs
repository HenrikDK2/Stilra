//! Measure Vulkan passes and rank observed compositor work on client surfaces (gpu_clients.py).

mod clients;
mod markdown;

use crate::events::Analyzer;
use crate::gpu_jobs;
use crate::json::{Dict, Value};
use crate::{num, obj, py};
use std::collections::HashMap;
use std::io;
use std::path::Path;

#[expect(
    unused_imports,
    reason = "repaint.py imports buffer_info; used once repaint is ported"
)]
pub use clients::buffer_info;
pub use markdown::markdown;

/// gpu_jobs.KINDS: the analyzer's registered event kinds.
pub const KINDS: &[&str] = gpu_jobs::KINDS;

const PATHS: &[&str] = &[
    "surface-readback",
    "surface-full-upload",
    "surface-damage-upload",
    "surface-import",
    "surface-cpu-conversion",
    "surface-resample",
    "surface-zero-copy",
    "surface-cached-import",
    "surface-reimport",
    "surface-import-failed",
    "surface-direct",
];
const SETUP: &[&str] = &[
    "surface-buffer",
    "surface-buffer-geometry",
    "surface-applied",
    "surface-scene",
    "surface-client",
    "surface-lazy-gate",
    "surface-buffer-viewport",
    "surface-viewport-fallback",
    "surface-upload-path",
    "surface-oversized",
];
/// gpu_state.INTERVAL_NS.
const INTERVAL_NS: i64 = 100_000_000;

/// gpu_clients.analyze: writes `gpu.evidence.json`.
pub fn analyze(
    directory: &Path,
    events: &Analyzer,
    capture: &Value,
    session: &Value,
    coverage: &Value,
    _frames: &[Value],
) -> io::Result<()> {
    let rows = KINDS
        .iter()
        .flat_map(|kind| events.get(kind))
        .map(|event| &**event);
    let wm = &coverage["wm.trace.json"];

    let loss = if wm.has("loss") {
        wm["loss"].clone()
    } else {
        obj! {}
    };
    gpu_jobs::write_evidence(directory, rows, capture, session, &loss)
}

pub fn gpu_pass(event: &Value) -> bool {
    let name = event["name"].s();
    name.starts_with("gpu-")
        && !gpu_jobs::is_kind(name)
        && event["ph"].s() == "X"
        && event["args"].has("arg1")
}

pub fn observed(event: &Value) -> bool {
    let name = event["name"].s();
    PATHS.contains(&name) || SETUP.contains(&name) || gpu_jobs::is_kind(name) || gpu_pass(event)
}

// TODO dedupe: analysis::distribution
fn distribution(values: impl IntoIterator<Item = Value>) -> Value {
    let mut ordered: Vec<Value> = values
        .into_iter()
        .filter(|value| !value.is_null())
        .collect();

    if ordered.is_empty() {
        return Value::Null;
    }

    ordered.sort_by(num::cmp);
    let count = ordered.len();
    let mut out = Dict::new();
    out.insert("samples", count);

    for rank in [50, 95, 99] {
        out.insert(
            format!("p{rank}"),
            ordered[(rank * count).div_ceil(100) - 1].clone(),
        );
    }

    out.insert("max", ordered[count - 1].clone());

    Value::Dict(out)
}

// TODO dedupe: analysis::frame_time
fn frame_time(frame: &Value) -> Value {
    for value in [&frame["duration_ns"], &frame["stages_ns"]["compose"]] {
        if value.truthy() {
            return value.clone();
        }
    }

    Value::Int(0)
}

fn pass_summary(events: &[crate::events::Event]) -> Value {
    let mut order: Vec<Vec<(String, i128)>> = Vec::new();
    let mut index: HashMap<(Option<i128>, Option<i128>), usize> = HashMap::new();

    for event in events.iter().filter(|event| gpu_pass(event)) {
        let args = &event["args"];

        let stage = match event["name"].s() {
            "gpu-scene-surface" => "gpu-scene",
            "gpu-upload-surface" => "gpu-upload",
            other => other,
        };

        let slot = *index
            .entry((event["pid"].as_i128(), args["arg0"].as_i128()))
            .or_insert_with(|| {
                order.push(Vec::new());
                order.len() - 1
            });
        let amount = args["arg1"].as_i128().unwrap_or(0);

        match order[slot].iter_mut().find(|(name, _)| name == stage) {
            Some((_, total)) => *total += amount,
            None => order[slot].push((stage.to_owned(), amount)),
        }
    }

    let complete: Vec<&Vec<(String, i128)>> = order
        .iter()
        .filter(|stages| stages.iter().any(|(name, _)| name == "gpu-output"))
        .collect();
    let total: i128 = complete
        .iter()
        .flat_map(|stages| stages.iter().map(|(_, value)| value))
        .sum();
    let mut names: Vec<&str> = complete
        .iter()
        .flat_map(|stages| stages.iter().map(|(name, _)| name.as_str()))
        .collect();
    names.sort_unstable();
    names.dedup();
    let mut out = Dict::new();

    for stage in names {
        let values: Vec<i128> = complete
            .iter()
            .filter_map(|stages| {
                stages
                    .iter()
                    .find(|(name, _)| name == stage)
                    .map(|(_, value)| *value)
            })
            .collect();
        let mut row = distribution(values.iter().map(|value| Value::from(*value)));
        let sum: i128 = values.iter().sum();

        let share = if total != 0 {
            Value::Float((100 * sum) as f64 / total as f64)
        } else {
            Value::Int(0)
        };
        row.set("share_percent", share);
        out.insert(stage, row);
    }

    Value::Dict(out)
}

fn clock_summary(samples: &[Value], frames: &[Value]) -> Value {
    let mut by_device: Vec<(String, Vec<&Value>)> = Vec::new();

    for sample in samples {
        let device = py::str_of(&sample["device"]);

        match by_device.iter_mut().find(|(name, _)| *name == device) {
            Some((_, rows)) => rows.push(sample),
            None => by_device.push((device, vec![sample])),
        }
    }

    let slow_cutoff = distribution(frames.iter().map(frame_time));

    if slow_cutoff.is_null() {
        return obj! {};
    }

    let mut result = Dict::new();

    for (device, mut rows) in by_device {
        rows.sort_by(|a, b| num::cmp(&a["mono_ns"], &b["mono_ns"]));
        let mut groups: Vec<(&str, Vec<&Value>)> = Vec::new();

        for frame in frames {
            let timestamp = if frame["presented_ns"].truthy() {
                &frame["presented_ns"]
            } else {
                &frame["frame_ns"]
            };
            let after = rows.partition_point(|row| num::cmp(&row["mono_ns"], timestamp).is_le());

            let Some(index) = after.checked_sub(1) else {
                continue;
            };

            if num::cmp(
                &num::sub(timestamp, &rows[index]["mono_ns"]),
                &Value::Int(INTERVAL_NS * 2),
            )
            .is_le()
            {
                let slow = frame["missed_vblank"].truthy()
                    || num::ge(&frame_time(frame), &slow_cutoff["p99"]);
                let group = if slow { "slow" } else { "other" };

                match groups.iter_mut().find(|(name, _)| *name == group) {
                    Some((_, matched)) => matched.push(rows[index]),
                    None => groups.push((group, vec![rows[index]])),
                }
            }
        }

        let mut device_groups = Dict::new();

        for (group, matched) in groups {
            let mut row = Dict::new();
            row.insert("frames", matched.len());

            for key in ["core_mhz", "memory_mhz", "busy_percent"] {
                row.insert(
                    key,
                    distribution(matched.iter().map(|row| row[key].clone())),
                );
            }

            device_groups.insert(group, row);
        }

        result.insert(device, device_groups);
    }

    Value::Dict(result)
}

pub fn clock_findings(gpu_clocks: &Value, clocks: &[Value]) -> Vec<Value> {
    let mut peaks: Vec<(String, Value)> = Vec::new();

    for row in clocks {
        let device = py::str_of(&row["device"]);

        let core = if row["core_mhz"].truthy() {
            row["core_mhz"].clone()
        } else {
            Value::Int(0)
        };

        match peaks.iter_mut().find(|(name, _)| *name == device) {
            Some((_, peak)) => {
                if num::cmp(&core, peak).is_gt() {
                    *peak = core;
                }
            }
            None => {
                let peak = if num::cmp(&core, &Value::Int(0)).is_gt() {
                    core
                } else {
                    Value::Int(0)
                };
                peaks.push((device, peak));
            }
        }
    }

    let mut findings = Vec::new();

    for (device, rows) in gpu_clocks.entries() {
        let core = &rows["slow"]["core_mhz"];
        let peak = peaks
            .iter()
            .find(|(name, _)| name == device)
            .map_or(Value::Int(0), |(_, peak)| peak.clone());

        if core.truthy() && core["p50"].f() < peak.f() / 2.0 {
            findings.push(obj! {
                "kind" => "gpu-clock",
                "cause" => "low-gpu-clock",
                "evidence" => format!(
                    "GPU {device} core median was {} MHz near {} slow frames \
                     (capture peak {} MHz). Clock samples show coincidence.",
                    py::str_of(&core["p50"]),
                    py::str_of(&core["samples"]),
                    py::str_of(&peak),
                ),
            });
        }
    }

    findings
}

/// Keys merged into the report data (`gpu_clocks`, `costly_clients`, ...).
pub fn summarize(
    events: &[crate::events::Event],
    surfaces: &Value,
    frames: &[Value],
    clocks: &[Value],
    seconds: f64,
) -> Dict {
    let costly = clients::client_summary(events, surfaces, seconds);
    let paths = clients::client_totals(&costly, seconds);
    let mut out = Dict::new();
    out.insert("gpu_passes", pass_summary(events));
    out.insert("gpu_job_outliers", gpu_jobs::slow_stages(events));
    out.insert("costly_clients", costly);
    out.insert("client_paths", paths);
    out.insert("gpu_clocks", clock_summary(clocks, frames));
    out
}
