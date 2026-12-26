//! Join Vulkan queue, pass, dependency and host fence evidence.

mod evidence;

use crate::json::{Dict, Value};
use crate::py::{self, int};
use std::collections::HashMap;

pub use evidence::write_evidence;

const SCHEMA_VERSION: i64 = 1;
const CLOCK_DOMAIN: &str = "linux-clock-monotonic";

const GPU_JOB_PASSES: &[&str] = &[
    "unknown",
    "gpu-upload",
    "gpu-upload-surface",
    "gpu-effects",
    "gpu-backdrop",
    "gpu-blur-downsample",
    "gpu-blur-horizontal",
    "gpu-blur-vertical",
    "gpu-scene",
    "gpu-scene-surface",
    "gpu-sdr-scene",
    "gpu-hdr-scene",
    "gpu-hdr-light",
    "gpu-hdr-code",
    "gpu-display-overlay",
    "gpu-capture-readback",
    "gpu-output",
    "gpu-test-backdrop",
    "gpu-dmabuf-color",
];

fn site(id: i128) -> Value {
    match id {
        1 => "render::gpu::compose::record_and_submit → Uploads::tuned_output".into(),
        2 => "render::gpu::compose::record_and_submit → hdr::submit (SDR)".into(),
        3 => "render::gpu::compose::record_and_submit → hdr::submit (HDR)".into(),
        _ => Value::Null,
    }
}

/// The registered event kinds, sorted.
pub const KINDS: &[&str] = &[
    "gpu-job-allocation",
    "gpu-job-dependency",
    "gpu-job-export",
    "gpu-job-fence",
    "gpu-job-memory",
    "gpu-job-pass",
    "gpu-job-pass-clock",
    "gpu-job-submit",
    "gpu-job-submit-delay",
    "gpu-job-test-dependency",
    "gpu-pipeline-cache",
    "gpu-pipeline-create",
];

pub fn is_kind(name: &str) -> bool {
    KINDS.binary_search(&name).is_ok()
}

fn or_none(value: &Value) -> Value {
    if value.truthy() {
        value.clone()
    } else {
        Value::Null
    }
}

fn decode(event: &Value) -> Value {
    let kind = event["name"].s();
    let values = &event["args"];
    let [submit, first, second, third] = ["arg0", "arg1", "arg2", "arg3"].map(|key| &values[key]);
    let mut args = Dict::new();
    let mut row = Dict::new();
    row.insert("kind", kind);
    row.insert("pid", &event["pid"]);
    row.insert("timestamp_ns", py::round0(event["ts"].f() * 1000.0));
    row.insert("uncertainty_ns", 0);
    row.insert("submit_id", or_none(submit));
    row.insert("args", Value::Null);

    if event.has("dur") {
        row.insert("duration_ns", py::round0(event["dur"].f() * 1000.0));
    }

    match kind {
        "gpu-job-submit" => {
            row.insert("frame_id", first);
            args.insert("submit_site_id", second);
            args.insert("submit_site", site(int(second)));
            args.insert("dependency_count", third);
        }
        "gpu-job-pass" | "gpu-job-pass-clock" => {
            let (stage, surface) = (
                int(first).div_euclid(1 << 32),
                int(first).rem_euclid(1 << 32),
            );
            let name = usize::try_from(stage)
                .ok()
                .and_then(|stage| GPU_JOB_PASSES.get(stage));
            args.insert("pass_name", name.copied());
            args.insert(
                "surface_id",
                if surface != 0 {
                    Value::from(surface)
                } else {
                    Value::Null
                },
            );

            if kind == "gpu-job-pass" {
                row.remove("timestamp_ns");
                row.remove("uncertainty_ns");
                args.insert("start_tick", second);
                args.insert("end_tick", third);
            } else {
                row.insert("uncertainty_ns", second);
                row.insert("duration_ns", third);
            }
        }
        "gpu-job-fence" => {
            args.insert("signal_ns", or_none(first));
            args.insert("signal_to_wake_ns", Value::Null);

            if first.truthy() {
                args.insert(
                    "signal_to_wake_ns",
                    crate::num::sub(row.get("timestamp_ns").unwrap_or(&Value::Null), first),
                );
            }
        }
        "gpu-job-dependency" => {
            args.insert("surface_id", first);
            args.insert("signal_ns", or_none(second));
            args.insert("stage_mask", third);

            if !second.truthy() {
                row.remove("duration_ns");
            }
        }
        "gpu-job-test-dependency" => {
            args.insert("signal_lower_bound_ns", first);
            args.insert("signal_upper_bound_ns", second);
            args.insert("stage_mask", third);
        }
        "gpu-job-memory" => {
            args.insert("heap_index", first);
            args.insert("estimated_usage_bytes", second);
            args.insert("estimated_budget_bytes", third);
        }
        "gpu-job-allocation" => args.insert("allocated_bytes", first),
        "gpu-pipeline-cache" => {
            args.insert("hit", first.truthy());
            args.insert("format", second);
            args.insert("modifier", third);
        }
        _ => {}
    }

    row.insert("args", args);

    Value::Dict(row)
}

type Key = (Option<i128>, Option<i128>);

fn key(row: &Value) -> Key {
    (row["pid"].as_i128(), row["submit_id"].as_i128())
}

fn args_mut(row: &mut Value) -> &mut Value {
    row.as_dict_mut()
        .and_then(|dict| dict.get_mut("args"))
        .expect("decoded row has args")
}

/// Decode the registered kinds of `events` and join each record to its submit.
pub fn jobs<'a>(events: impl IntoIterator<Item = &'a Value>) -> Vec<Value> {
    let mut records: Vec<Value> = events
        .into_iter()
        .filter(|event| is_kind(event["name"].s()))
        .map(decode)
        .collect();
    // Keys keep first-seen order; the last submit wins.
    let mut order: Vec<Key> = Vec::new();
    let mut submits: HashMap<Key, usize> = HashMap::new();

    for (index, row) in records.iter().enumerate() {
        if row["kind"].s() == "gpu-job-submit" && submits.insert(key(row), index).is_none() {
            order.push(key(row));
        }
    }

    let mut first_pass: HashMap<Key, usize> = HashMap::new();

    for index in 0..records.len() {
        let key = key(&records[index]);

        if records[index]["kind"].s() == "gpu-job-pass-clock" {
            let earlier = first_pass.get(&key).is_some_and(|&best| {
                crate::num::cmp(
                    &records[index]["timestamp_ns"],
                    &records[best]["timestamp_ns"],
                )
                .is_ge()
            });

            if !earlier {
                first_pass.insert(key, index);
            }

            if records[index]["args"]["pass_name"].s() == "gpu-output" {
                let end = crate::num::add(
                    &records[index]["timestamp_ns"],
                    &records[index]["duration_ns"],
                );
                args_mut(&mut records[index]).set("completion_ns", end);
            }
        }

        if let Some(&submit) = submits.get(&key) {
            let frame = records[submit]["frame_id"].clone();
            let site = records[submit]["args"]["submit_site"].clone();
            let submitted = records[submit]["timestamp_ns"].clone();
            let row = &mut records[index];
            row.set("frame_id", frame);
            let dependency = row["kind"].s() == "gpu-job-dependency";
            let args = args_mut(row);
            args.set("submit_site", site);

            if dependency && !args["signal_ns"].is_null() {
                let pending = crate::num::sub(&args["signal_ns"], &submitted);

                let pending = if pending.f() > 0.0 {
                    pending
                } else {
                    Value::Int(0)
                };
                args.set("pending_after_submit_ns", pending);
            }
        }
    }

    for key in &order {
        let submit = submits[key];

        let (start, uncertainty) = match first_pass.get(key) {
            Some(&interval) => (
                crate::num::sub(
                    &records[interval]["timestamp_ns"],
                    &records[submit]["timestamp_ns"],
                ),
                records[interval]["uncertainty_ns"].clone(),
            ),
            None => (Value::Null, Value::Null),
        };

        let args = args_mut(&mut records[submit]);
        args.set("submit_to_gpu_start_ns", start);
        args.set("submit_to_gpu_start_uncertainty_ns", uncertainty);
    }

    records
}

const TIMED: &[&str] = &[
    "gpu-job-submit",
    "gpu-job-submit-delay",
    "gpu-job-dependency",
    "gpu-job-test-dependency",
    "gpu-job-pass",
    "gpu-job-pass-clock",
    "gpu-pipeline-create",
];

/// The longest record per pass name (or kind), longest first.
pub fn slow_stages(events: &[crate::events::Event]) -> Value {
    let mut rows = Dict::new();

    for record in jobs(events.iter().map(|event| &**event)) {
        let duration = &record["duration_ns"];

        if duration.is_null() || !TIMED.contains(&record["kind"].s()) {
            continue;
        }

        let stage = if record["args"].has("pass_name") {
            &record["args"]["pass_name"]
        } else {
            &record["kind"]
        };

        let stage = match stage {
            Value::Null => "null".to_owned(),
            other => py::str_of(other),
        };

        if rows
            .get(&stage)
            .is_none_or(|best| crate::num::cmp(duration, &best["duration_ns"]).is_gt())
        {
            rows.insert(stage, record);
        }
    }

    // perf-ok: stable order matters (ties keep input order)
    rows.sort_by(|a, b| crate::num::cmp(&b.1["duration_ns"], &a.1["duration_ns"]));

    Value::Dict(rows)
}

#[test]
fn packed_pass_ids_keep_the_producers_wire_order() {
    for (id, name) in [
        (1_i64, "gpu-upload"),
        (2_i64, "gpu-upload-surface"),
        (3_i64, "gpu-effects"),
        (4_i64, "gpu-backdrop"),
        (5_i64, "gpu-blur-downsample"),
        (6_i64, "gpu-blur-horizontal"),
        (7_i64, "gpu-blur-vertical"),
        (8_i64, "gpu-scene"),
        (9_i64, "gpu-scene-surface"),
        (10_i64, "gpu-sdr-scene"),
        (11_i64, "gpu-hdr-scene"),
        (12_i64, "gpu-hdr-light"),
        (13_i64, "gpu-hdr-code"),
        (14_i64, "gpu-display-overlay"),
        (15_i64, "gpu-capture-readback"),
        (16_i64, "gpu-output"),
        (17_i64, "gpu-test-backdrop"),
        (18_i64, "gpu-dmabuf-color"),
    ] {
        let row =
            decode(&crate::obj! {"name"=>"gpu-job-pass","args"=>crate::obj!{"arg1"=>(id<<32)|5}});
        assert_eq!(row["args"]["pass_name"].s(), name);
        assert_eq!(row["args"]["surface_id"].i(), 5);
    }
}
