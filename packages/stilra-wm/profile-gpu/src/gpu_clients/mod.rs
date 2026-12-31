//! Measure Vulkan passes and rank observed compositor work on client surfaces.

mod clients;
mod markdown;

#[cfg(test)]
mod tests;

use crate::analysis::{distribution, frame_time};
use crate::events::Analyzer;
use crate::gpu_jobs;
use crate::json::{Dict, Value};
use crate::{num, obj, py};
use std::io;
use std::path::Path;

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

#[inline]
pub fn observed(event: &Value) -> bool {
    let name = event["name"].s();
    PATHS.contains(&name) || SETUP.contains(&name) || gpu_jobs::is_kind(name) || gpu_pass(event)
}

fn clock_summary(samples: &[Value], frames: &[Value]) -> Value {
    let mut by_device = crate::diag_stats::Ordered::<String, Vec<&Value>>::default();
    for sample in samples {
        by_device
            .entry(py::str_of(&sample["device"]), Vec::new)
            .push(sample);
    }

    let slow_cutoff = distribution(frames.iter().map(frame_time));

    if slow_cutoff.is_null() {
        return obj! {};
    }

    let mut result = Dict::new();

    for (device, mut rows) in by_device.items {
        // perf-ok: stable order matters (ties keep input order)
        rows.sort_by(|a, b| num::cmp(&a["mono_ns"], &b["mono_ns"]));
        let mut groups =
            crate::diag_stats::Ordered::<_, (usize, std::collections::BTreeSet<usize>)>::default();

        for frame in frames {
            if !frame["device"].is_null() && py::str_of(&frame["device"]) != device {
                continue;
            }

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

                let (count, indices) = groups.entry(group, Default::default);
                *count += 1;
                indices.insert(index);
            }
        }

        let mut device_groups = Dict::new();

        for (group, (count, matched)) in groups.items {
            let mut row = Dict::new();
            row.insert("frames", count);

            for key in ["core_mhz", "memory_mhz", "busy_percent"] {
                row.insert(
                    key,
                    distribution(matched.iter().map(|&index| rows[index][key].clone())),
                );
            }

            device_groups.insert(group, row);
        }

        result.insert(device, device_groups);
    }

    Value::Dict(result)
}

pub fn clock_findings(gpu_clocks: &Value, clocks: &[Value]) -> Vec<Value> {
    let mut peaks = std::collections::HashMap::new();
    for row in clocks {
        let core = &row["core_mhz"];
        let peak = peaks
            .entry(py::str_of(&row["device"]))
            .or_insert(Value::Int(0));
        if core.is_number() && num::cmp(core, peak).is_gt() {
            *peak = core.clone();
        }
    }

    let mut findings = Vec::new();

    for (device, rows) in gpu_clocks.entries() {
        let core = &rows["slow"]["core_mhz"];
        let peak = peaks.get(device.as_str()).unwrap_or(&Value::Int(0));

        if core.truthy() && core["p50"].f() < peak.f() / 2.0 {
            findings.push(obj! {
                "kind" => "gpu-clock",
                "cause" => "low-gpu-clock",
                "evidence" => format!(
                    "GPU {device} core median was {} MHz across {} samples near slow frames \
                     (capture peak {} MHz). Clock samples show coincidence.",
                    py::str_of(&core["p50"]),
                    py::str_of(&core["samples"]),
                    py::str_of(peak),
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
) -> Dict {
    let costly = clients::client_summary(events, surfaces);
    let mut out = Dict::new();
    out.insert("gpu_job_outliers", gpu_jobs::slow_stages(events));
    out.insert("costly_clients", costly);
    out.insert("gpu_clocks", clock_summary(clocks, frames));
    out
}
