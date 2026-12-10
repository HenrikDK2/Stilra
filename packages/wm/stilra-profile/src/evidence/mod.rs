//! Versioned profiler evidence: sidecars, coverage and exit tails (evidence.py, contract.py).

mod exit;

use crate::json::{self, Dict, Value};
use crate::{num, obj, py};
use std::fs;
use std::path::Path;

pub use exit::exit_evidence;

pub const SCHEMA_VERSION: i64 = 1;
pub const CLOCK_DOMAIN: &str = "linux-clock-monotonic";
const LOSS_FIELDS: [&str; 3] = ["dropped", "overwritten", "lane_exhausted"];

/// Python `type(value) is int`.
fn is_int(value: &Value) -> bool {
    matches!(value, Value::Int(_) | Value::Big(_))
}

pub fn clock_mismatch(capture: &Value, profile: &Value) -> bool {
    ["schema_version", "clock_domain", "boot_id"]
        .iter()
        .any(|key| {
            capture[*key].truthy() && profile[*key].truthy() && capture[*key] != profile[*key]
        })
}

/// contract.complete: complete status with every loss counter an int zero.
pub fn complete(coverage: &Value) -> bool {
    // A missing `loss` is `{}`: no int counters, so incomplete like a non-object.
    let loss = &coverage["loss"];

    matches!(loss, Value::Dict(_))
        && coverage["status"].s() == "complete"
        && LOSS_FIELDS
            .iter()
            .all(|field| is_int(&loss[*field]) && loss[*field].i() == 0)
}

/// Python `unavailable(reason, status)`.
pub fn unavailable(reason: &str, status: &str) -> Value {
    obj! { "status" => status, "reason" => reason, "loss" => obj! {} }
}

fn with_status(mut result: Dict, status: &str, reason: &str) -> Value {
    result.insert("status", status);
    result.insert("reason", reason);

    Value::Dict(result)
}

fn trace_coverage(
    capture: &Value,
    producer: &Value,
    dropped: &Value,
    overwritten: &Value,
) -> Value {
    let profile = if producer.has("profile") {
        producer["profile"].clone()
    } else {
        obj! {}
    };
    let exhausted = &profile["lane_exhausted"];
    let net_dropped = if is_int(dropped)
        && is_int(exhausted)
        && num::ge(exhausted, &Value::Int(0))
        && num::ge(dropped, exhausted)
    {
        num::sub(dropped, exhausted)
    } else {
        Value::Null
    };
    let loss = obj! {
        "dropped" => net_dropped,
        "overwritten" => overwritten,
        "lane_exhausted" => exhausted,
    };

    let (start, end) = (&profile["start_ns"], &profile["end_ns"]);
    let mut result = Dict::new();
    result.insert("status", "complete");
    result.insert("start_ns", start.clone());
    result.insert("end_ns", end.clone());
    result.insert("loss", loss);

    let begin = if capture.has("start_mono_ns") {
        capture["start_mono_ns"].clone()
    } else {
        Value::Int(0)
    };
    let expected_end = num::add(&begin, &capture["duration_ns"]);

    if clock_mismatch(capture, &profile) {
        return with_status(result, "unavailable", "clock or schema mismatch");
    }

    let identified = ["boot_id", "clock_domain", "schema_version"]
        .iter()
        .all(|key| capture[*key].truthy() && capture[*key] == profile[*key]);

    if !identified {
        return with_status(result, "partial", "producer clock identity missing");
    }

    if !complete(&Value::Dict(result.clone())) {
        return with_status(result, "partial", "producer loss or unknown loss counters");
    }

    let below = |a: &Value, b: &Value| num::cmp(a, b) == std::cmp::Ordering::Less;

    if !is_int(start) || !is_int(end) || below(&begin, start) || below(end, &expected_end) {
        return with_status(
            result,
            "partial",
            "snapshot does not cover the capture window",
        );
    }

    Value::Dict(result)
}

pub fn coverage(
    capture: &Value,
    producers: &Dict,
    dropped: &Dict,
    overwritten: &Dict,
    samples: &[Value],
    directory: &Path,
) -> Value {
    let null = Value::Null;
    let mut sources = Dict::new();

    for (name, producer) in producers.iter() {
        let lost = dropped.get(name).unwrap_or(&null);
        let overwritten = overwritten.get(name).unwrap_or(&null);
        sources.insert(
            name.clone(),
            trace_coverage(capture, producer, lost, overwritten),
        );
    }

    let frames = sources.get("wm.trace.json").cloned();
    sources.insert(
        "frames",
        frames.unwrap_or_else(|| unavailable("compositor trace missing", "unavailable")),
    );
    let mut components = unavailable("component registration is best effort", "partial");

    if capture["missing_component_dumps"].truthy() {
        components.set("missing", capture["missing_component_dumps"].clone());
    }

    sources.insert("components", components);
    sources.insert(
        "process_samples",
        if samples.is_empty() {
            unavailable("process sampling inactive", "unavailable")
        } else {
            unavailable("periodic samples can miss short-lived activity", "partial")
        },
    );
    sources.insert(
        "perf",
        if directory.join("perf.data").is_file() {
            unavailable("sampled call stacks", "partial")
        } else {
            unavailable("perf inactive, unavailable or denied", "unavailable")
        },
    );
    sources.insert(
        "exit_spool",
        unavailable("exit tails are opt-in and may be evicted", "partial"),
    );
    Value::Dict(sources)
}

/// contract.read_sidecar: the evidence document, or the Python error text.
fn read_sidecar(path: &Path, capture_id: &Value, boot_id: &Value) -> Result<Value, String> {
    let shown = path.display();

    if path.is_dir() {
        return Err(format!(
            "[Errno 21] Is a directory: {}",
            py::repr_str(&shown.to_string())
        ));
    }

    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    let document = json::parse(&bytes).map_err(|error| error.to_string())?;

    if !matches!(document, Value::Dict(_)) {
        return Err(format!("{shown}: expected an evidence object"));
    }

    if !is_int(&document["schema_version"])
        || document["schema_version"] != Value::Int(SCHEMA_VERSION)
    {
        return Err(format!("{shown}: unsupported schema_version"));
    }

    let clock = Value::from(CLOCK_DOMAIN);

    for (key, expected) in [
        ("clock_domain", &clock),
        ("capture_id", capture_id),
        ("boot_id", boot_id),
    ] {
        if !expected.truthy() || document[key] != *expected {
            return Err(format!("{shown}: incompatible {key}"));
        }
    }

    let envelope = document["source"].as_str().is_some()
        && matches!(document["coverage"], Value::Dict(_))
        && matches!(document["records"], Value::List(_));

    if !envelope {
        return Err(format!("{shown}: invalid evidence envelope"));
    }

    Ok(document)
}

/// report.json `evidence`: the accepted / rejected sidecar index.
pub fn sidecars(directory: &Path, capture: &Value) -> Value {
    let mut names: Vec<String> = fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".evidence.json") && name != "collector.evidence.json")
        .collect();
    names.sort();
    let mut accepted = Vec::new();
    let mut rejected = Dict::new();

    for name in names {
        match read_sidecar(
            &directory.join(&name),
            &capture["capture_id"],
            &capture["boot_id"],
        ) {
            Ok(data) => accepted.push(obj! {
                "file" => &name,
                "source" => &data["source"],
                "coverage" => &data["coverage"],
            }),
            Err(error) => rejected.insert(name, error),
        }
    }

    obj! { "accepted" => accepted, "rejected" => rejected }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_requires_zero_int_loss() {
        let loss = obj! { "dropped" => 0, "overwritten" => 0, "lane_exhausted" => 0 };
        let mut coverage = obj! { "status" => "complete", "loss" => loss };
        assert!(complete(&coverage));
        coverage.set(
            "loss",
            obj! { "dropped" => 0, "overwritten" => Value::Null, "lane_exhausted" => 0 },
        );
        assert!(!complete(&coverage));
        assert!(!complete(&Value::Null));
    }
}
