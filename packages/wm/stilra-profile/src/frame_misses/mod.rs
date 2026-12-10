//! Counts and timing distributions for compositor frame attribution (frame_misses.py).

mod markdown;

use crate::analysis::{Groups, Key, distribution, json_key, key};
use crate::json::{self, Dict, Style, Value};
use crate::num::{self, cmp};
use crate::{list, obj, py};
use std::collections::{BTreeMap, HashMap};

pub use markdown::markdown;

fn cause_stages(cause: &str) -> Option<&'static [&'static str]> {
    Some(match cause {
        "input-dispatch" => &["input dispatch delay"],
        "client-late" => &["client deadline overrun"],
        "buffer-not-ready" => &["buffer readiness wait"],
        "wm-cpu" => &["compose CPU"],
        "gpu" => &["GPU submit to done", "GPU vblank overrun"],
        "kms-commit" => &["KMS commit", "KMS test"],
        "scheduling" => &["runnable off CPU"],
        "deadline-plan" => &["repaint wake delay"],
        "unobserved" => &["vblank overrun"],
        "idle" => &[],
        _ => return None,
    })
}

const PAIRS: [(&str, &str, &str); 10] = [
    ("input to flip", "input_arrival_ns", "presented_ns"),
    (
        "repaint wake delay",
        "repaint_deadline_ns",
        "repaint_wake_ns",
    ),
    ("compose CPU", "compose_start_ns", "compose_end_ns"),
    ("GPU submit to done", "gpu_submit_ns", "gpu_done_ns"),
    ("flip event delivery", "presented_ns", "page_flip_event_ns"),
    ("vblank overrun", "planned_vblank_ns", "presented_ns"),
    (
        "commit apply span",
        "first_commit_applied_ns",
        "last_commit_applied_ns",
    ),
    (
        "client deadline overrun",
        "target_vblank_ns",
        "last_commit_received_ns",
    ),
    (
        "buffer readiness wait",
        "last_commit_received_ns",
        "buffer_ready_ns",
    ),
    ("GPU vblank overrun", "planned_vblank_ns", "gpu_done_ns"),
];

fn intervals(frame: &Value) -> Vec<(String, Value)> {
    let mut found = Vec::new();

    if !frame["cause_span_ns"].is_null() {
        found.push((
            py::str_of(&frame["primary_cause"]),
            frame["cause_span_ns"].clone(),
        ));
    }

    for (label, start, end) in PAIRS {
        if !frame[start].is_null() && !frame[end].is_null() {
            let elapsed = num::sub(&frame[end], &frame[start]);

            let elapsed = if cmp(&elapsed, &Value::Int(0)).is_gt() {
                elapsed
            } else {
                Value::Int(0)
            };
            found.push((label.to_owned(), elapsed));
        }
    }

    for attempt in frame["kms_atomic"].items() {
        let stage = if attempt["test_only"].truthy() {
            "KMS test"
        } else {
            "KMS commit"
        };
        found.push((
            stage.to_owned(),
            num::sub(&attempt["end_ns"], &attempt["start_ns"]),
        ));
    }

    for (label, field) in [
        ("runnable off CPU", "scheduler_delay_ns"),
        ("input dispatch delay", "input_dispatch_delay_ns"),
    ] {
        if !frame[field].is_null() {
            found.push((label.to_owned(), frame[field].clone()));
        }
    }

    found
}

pub fn summary(frames: &[Value]) -> Value {
    let mut outputs = Groups::new();

    for frame in frames {
        outputs.push(&frame["output"], frame);
    }

    Value::Dict(
        outputs
            .rows
            .iter()
            .map(|(name, rows)| (json_key(name), output(rows)))
            .collect(),
    )
}

/// Python `Counter` in first-seen order.
#[derive(Default)]
struct Counter {
    index: HashMap<Key, usize>,
    rows: Vec<(Value, i64)>,
}

impl Counter {
    fn add(&mut self, value: &Value) {
        let rows = &mut self.rows;
        let slot = *self.index.entry(key(value)).or_insert_with(|| {
            rows.push((value.clone(), 0));
            rows.len() - 1
        });
        self.rows[slot].1 += 1;
    }

    fn get(&self, value: &Value) -> i64 {
        self.index
            .get(&key(value))
            .map_or(0, |&slot| self.rows[slot].1)
    }

    /// `most_common(count)` as `[value, count]` pairs.
    fn most_common(&self, count: usize) -> Vec<Value> {
        let mut rows: Vec<&(Value, i64)> = self.rows.iter().collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.1));

        rows.into_iter()
            .take(count)
            .map(|(value, count)| list![value, *count])
            .collect()
    }
}

/// Python `sorted({field for row in rows if keep(row[field])})`.
fn sorted_set(rows: &[&Value], field: &str, keep: impl Fn(&Value) -> bool) -> Vec<Value> {
    let mut values: Vec<Value> = rows
        .iter()
        .map(|row| row[field].clone())
        .filter(|value| keep(value))
        .collect();
    values.sort_by(cmp);
    values.dedup_by(|a, b| key(a) == key(b));

    values
}

/// `value` as a dict with its keys in sorted order.
fn sorted_keys(value: &Value) -> Value {
    let mut mode: Vec<(&crate::json::Key, &Value)> = value.entries().collect();
    mode.sort_by(|a, b| a.0.cmp(b.0));
    let mode: Dict = mode
        .into_iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();

    Value::Dict(mode)
}

/// Per-stage distributions keyed by stage name.
fn distributions(durations: BTreeMap<String, Vec<Value>>) -> Value {
    Value::Dict(
        durations
            .into_iter()
            .map(|(stage, values)| (stage, distribution(values)))
            .collect(),
    )
}

fn output(frames: &[&Value]) -> Value {
    let mut durations: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut causes = Counter::default();
    let mut vblank_causes = Counter::default();
    let mut basis = Counter::default();
    let mut modes = Counter::default();
    let mut mode_values: HashMap<Key, Value> = HashMap::new();
    let mut surfaces: HashMap<String, Counter> = HashMap::new();
    let mut spans: HashMap<String, Vec<Value>> = HashMap::new();

    for frame in frames {
        let cause = &frame["primary_cause"];

        if cause.truthy() {
            causes.add(cause);
        }

        if frame["missed_vblank"].truthy() {
            vblank_causes.add(cause);
        }

        let unavailable = Value::from("unavailable");
        basis.add(if frame.has("presentation_basis") {
            &frame["presentation_basis"]
        } else {
            &unavailable
        });

        if !frame["kms_present_mode"].is_null() {
            let mode = sorted_keys(&frame["kms_present_mode"]);
            let id = Value::Str(json::dumps(&mode, Style::Compact));
            mode_values.entry(key(&id)).or_insert(mode);
            modes.add(&id);
        }

        let cause_name = cause.truthy().then(|| py::str_of(cause));

        for (stage, elapsed) in intervals(frame) {
            if let Some(name) = &cause_name {
                let spanned = match cause_stages(name) {
                    Some(stages) => stages.contains(&stage.as_str()),
                    None => stage == *name,
                };

                if spanned {
                    spans.entry(name.clone()).or_default().push(list![
                        elapsed.clone(),
                        stage.as_str(),
                        &frame["frame"]
                    ]);
                }
            }

            durations.entry(stage).or_default().push(elapsed);
        }

        if let (Some(name), false) = (&cause_name, frame["oldest_surface_id"].is_null()) {
            surfaces
                .entry(name.clone())
                .or_default()
                .add(&frame["oldest_surface_id"]);
        }
    }

    let missed: i64 = causes.rows.iter().map(|(_, count)| count).sum();
    let basis: Dict = basis
        .rows
        .iter()
        .map(|(value, count)| (json_key(value), Value::Int(*count)))
        .collect();
    let modes: Vec<Value> = modes
        .rows
        .iter()
        .map(|(id, count)| obj! { "mode" => mode_values[&key(id)].clone(), "frames" => *count })
        .collect();
    let mut ordered: Vec<&(Value, i64)> = causes.rows.iter().collect();
    ordered.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| cmp(&a.0, &b.0)));
    let causes: Vec<Value> = ordered
        .into_iter()
        .map(|(cause, count)| {
            let name = py::str_of(cause);
            let mut spans = spans.remove(&name).unwrap_or_default();
            spans.sort_by(|a, b| cmp(b, a));
            spans.truncate(3);
            obj! {
                "cause" => cause,
                "count" => *count,
                "missed_vblanks" => vblank_causes.get(cause),
                "share" => *count as f64 / missed as f64,
                "surfaces" => surfaces
                    .get(&name)
                    .map(|counter| counter.most_common(3))
                    .unwrap_or_default(),
                "spans" => spans,
            }
        })
        .collect();
    let present = |value: &Value| !value.is_null();

    obj! {
        "frames" => frames.len(),
        "attributed_frames" => missed,
        "missed_vblanks" => frames.iter().filter(|frame| frame["missed_vblank"].truthy()).count(),
        "presentation_basis" => basis,
        "kms_present_modes" => modes,
        "wm_cpus" => sorted_set(frames, "wm_cpu", present),
        "wm_scheduler_policies" => sorted_set(frames, "wm_scheduler_policy", present),
        "wm_latency_grants" => sorted_set(frames, "wm_latency_grant", Value::truthy),
        "causes" => causes,
        "stages_ns" => distributions(durations),
    }
}
