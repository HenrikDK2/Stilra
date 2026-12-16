//! The `gpu.evidence.json` sidecar (gpu_jobs.write_evidence).

use super::{CLOCK_DOMAIN, SCHEMA_VERSION, jobs};
use crate::json::{self, Style, Value};
use crate::obj;
use std::io;
use std::path::Path;

fn coverage<'a>(
    records: impl IntoIterator<Item = &'a Value>,
    kinds: &[&str],
    loss: &Value,
    reason: &str,
) -> Value {
    if !records
        .into_iter()
        // perf-ok: small bounded `kinds`; linear scan beats building an index
        .any(|row| kinds.contains(&row["kind"].s()))
    {
        return obj! { "status" => "unavailable", "reason" => reason, "loss" => loss };
    }

    obj! {
        "status" => "partial",
        "reason" => "observed compositor graphics queue samples",
        "loss" => loss,
    }
}

/// Python `a == b` for the JSON values compared here (numbers by value).
fn equal(left: &Value, right: &Value) -> bool {
    if left.is_number() && right.is_number() {
        crate::num::cmp(left, right).is_eq()
    } else {
        left == right
    }
}

/// Write `gpu.evidence.json` only when the collector can identify the process generation.
pub fn write_evidence<'a>(
    directory: &Path,
    events: impl IntoIterator<Item = &'a Value>,
    capture: &Value,
    session: &Value,
    loss: &Value,
) -> io::Result<()> {
    if !["capture_id", "boot_id"]
        .iter()
        .all(|key| capture[*key].truthy())
    {
        return Ok(());
    }

    let mut records = Vec::new();
    let start_ticks = &capture["process_start_ticks"];
    let compositor_pid = &capture["wm_pid"];

    if start_ticks.truthy() && compositor_pid.truthy() {
        for mut row in jobs(events) {
            if equal(&row["pid"], compositor_pid) {
                row.set("process_start_ticks", start_ticks.clone());
                records.push(row);
            }
        }
    }

    let reason = if session["renderer"].s() == "software" {
        "software renderer"
    } else {
        "capability or capture unavailable"
    };
    let signalled: Vec<&Value> = records
        .iter()
        .filter(|row| row["args"]["signal_ns"].truthy())
        .collect();
    let cover = |kinds: &[&str]| coverage(&records, kinds, loss, reason);
    let coverage_value = obj! {
        "submit" => cover(&["gpu-job-submit"]),
        "gpu_clock" => cover(&["gpu-job-pass-clock"]),
        "device_ticks" => cover(&["gpu-job-pass", "gpu-job-pass-clock"]),
        "dependencies" => cover(&["gpu-job-dependency"]),
        "dependency_signal" => coverage(
            signalled.iter().copied(),
            &["gpu-job-dependency"],
            loss,
            reason,
        ),
        "fence_signal" => coverage(signalled.iter().copied(), &["gpu-job-fence"], loss, reason),
        "pipeline_create" => cover(&["gpu-pipeline-create"]),
        "pipeline_cache" => cover(&["gpu-pipeline-cache"]),
        "driver_shader_cache" => obj! {
            "status" => "unavailable",
            "reason" => "Vulkan driver cache feedback is unobserved",
            "loss" => loss,
        },
        "heap_budget" => cover(&["gpu-job-memory"]),
    };

    let document = obj! {
        "schema_version" => SCHEMA_VERSION,
        "capture_id" => &capture["capture_id"],
        "boot_id" => &capture["boot_id"],
        "clock_domain" => CLOCK_DOMAIN,
        "source" => "gpu",
        "coverage" => coverage_value,
        "records" => records,
    };

    let mut content = json::dumps(&document, Style::Spaced);
    content.push('\n');
    crate::report::atomic(directory, "gpu.evidence.json", content.as_bytes())
}
