//! Frame distributions and ranked findings from the compositor export (analysis.py,
//! compare.frame_metrics).

mod findings;
mod surfaces;

use crate::events::Applied;
use crate::json::{Dict, Value, repr_f64};
use crate::num::{self, cmp};
use crate::{obj, py};
use findings::{deadline_findings, missed_time, stage_findings, timed};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};

pub use surfaces::{Source, generations};

/// A hashable stand-in for a Python dict key or set member: integral numbers (and bools)
/// compare equal across `int`/`float` like Python's `1 == 1.0`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Int(i128),
    Text(String),
}

/// The [`Key`] of `value`.
pub fn key(value: &Value) -> Key {
    match value {
        Value::Str(text) => Key::Text(format!("s{text}")),
        Value::Null => Key::Text("n".into()),
        Value::Float(number) if number.fract() != 0.0 || !number.is_finite() => {
            Key::Text(repr_f64(*number))
        }
        other => other.as_i128().map_or_else(
            || Key::Text(crate::json::dumps(other, crate::json::Style::Compact)),
            Key::Int,
        ),
    }
}

/// The JSON object key Python's `json.dumps` writes for a dict key `value`.
pub fn json_key(value: &Value) -> String {
    match value {
        Value::Str(text) => text.clone(),
        Value::Null => "null".into(),
        Value::Bool(flag) => flag.to_string(),
        Value::Float(number) => repr_f64(*number),
        other => py::str_of(other),
    }
}

/// Values grouped by a key in first-seen order (Python `defaultdict(list)` iteration).
pub struct Groups<'a> {
    index: HashMap<Key, usize>,
    pub rows: Vec<(&'a Value, Vec<&'a Value>)>,
}

impl<'a> Groups<'a> {
    pub fn new() -> Self {
        Self {
            index: HashMap::new(),
            rows: Vec::new(),
        }
    }

    pub fn push(&mut self, group: &'a Value, row: &'a Value) {
        let rows = &mut self.rows;
        let slot = *self.index.entry(key(group)).or_insert_with(|| {
            rows.push((group, Vec::new()));
            rows.len() - 1
        });
        self.rows[slot].1.push(row);
    }
}

/// Python `analysis.distribution`: sample count, nearest-rank p50/p95/p99 and max, or `None`.
pub fn distribution(values: impl IntoIterator<Item = Value>) -> Value {
    let mut ordered: Vec<Value> = values
        .into_iter()
        .filter(|value| !value.is_null())
        .collect();

    if ordered.is_empty() {
        return Value::Null;
    }

    ordered.sort_by(cmp);
    let count = ordered.len();
    let rank = |rank: usize| ordered[(rank * count).div_ceil(100) - 1].clone();

    obj! {
        "samples" => count,
        "p50" => rank(50),
        "p95" => rank(95),
        "p99" => rank(99),
        "max" => ordered[count - 1].clone(),
    }
}

/// Python `frame.get("duration_ns") or frame["stages_ns"].get("compose") or 0`.
pub fn frame_time(frame: &Value) -> Value {
    let duration = &frame["duration_ns"];

    if duration.truthy() {
        return duration.clone();
    }

    let compose = &frame["stages_ns"]["compose"];

    if compose.truthy() {
        compose.clone()
    } else {
        Value::Int(0)
    }
}

/// Report keys `outputs`, `worst_frames`, `findings`, `surfaces` and `apps`.
pub fn summarize_frames(frames: &[Value], applied: &Applied, duration: f64) -> Dict {
    let mut outputs = Groups::new();

    for frame in frames {
        outputs.push(&frame["output"], frame);
    }

    let mut findings = Vec::new();
    let mut summary = Dict::new();

    for (output, rows) in &outputs.rows {
        let causes = deadline_findings(output, rows, &mut findings);
        let names: BTreeSet<&crate::json::Key> = rows
            .iter()
            .flat_map(|row| row["stages_ns"].entries().map(|(name, _)| name))
            .collect();
        let stages: Dict = names
            .into_iter()
            .map(|stage| {
                (
                    stage.clone(),
                    distribution(
                        rows.iter()
                            .map(|row| row["stages_ns"][stage.as_str()].clone()),
                    ),
                )
            })
            .collect();
        let compose = stages.get("compose").cloned().unwrap_or_default();
        let missed: i64 = causes.values().map(Value::i).sum();
        summary.insert(
            json_key(output),
            obj! {
                "frames" => rows.len(),
                "missed" => missed,
                "miss_causes" => causes,
                "frame_ns" => distribution(rows.iter().map(|row| timed(row))),
                "input_to_photon_ns" => distribution(
                    rows.iter().map(|row| row["input_to_photon_ns"].clone()),
                ),
                "commit_to_photon_ns" => distribution(
                    rows.iter().map(|row| row["commit_to_photon_ns"].clone()),
                ),
                "stages_ns" => stages,
            },
        );
        stage_findings(output, rows, &compose, &mut findings);
    }

    let mut worst: Vec<(Value, &Value)> = frames
        .iter()
        .map(|frame| {
            let (time, missed) = (frame_time(frame), missed_time(frame));
            (
                if cmp(&missed, &time) == Ordering::Greater {
                    missed
                } else {
                    time
                },
                frame,
            )
        })
        .collect();
    worst.sort_by(|a, b| cmp(&b.0, &a.0));
    findings.sort_by(|a, b| {
        let count = |row: &Value| {
            if row.has("count") {
                row["count"].clone()
            } else {
                Value::Int(0)
            }
        };

        cmp(&b["score"], &a["score"]).then_with(|| cmp(&count(b), &count(a)))
    });

    let mut result = Dict::new();
    result.insert("outputs", summary);
    result.insert(
        "worst_frames",
        worst
            .into_iter()
            .take(20)
            .map(|(_, frame)| frame.clone())
            .collect::<Vec<_>>(),
    );
    result.insert("findings", findings);
    let (surfaces, apps) = surfaces::summarize_surfaces(frames, applied, duration);
    result.insert("surfaces", surfaces);
    result.insert("apps", apps);

    result
}

/// compare.frame_metrics: report.json `comparison_outputs`.
pub fn frame_metrics(frames: &[Value], begin: i64, end: i64) -> Value {
    let mut outputs = Groups::new();
    let (begin, end) = (Value::Int(begin), Value::Int(end));

    for frame in frames {
        let stamp = &frame["frame_ns"];

        if num::ge(stamp, &begin) && cmp(stamp, &end) == Ordering::Less {
            outputs.push(&frame["output"], frame);
        }
    }

    let metrics = outputs.rows.iter().map(|(output, rows)| {
        let metrics = obj! {
            "frames" => rows.len(),
            "misses" => rows.iter().filter(|row| row["miss_reason"].truthy()).count(),
            "timing" => distribution(rows.iter().map(|row| timed(row))),
        };

        (json_key(output), metrics)
    });

    Value::Dict(metrics.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list;

    #[test]
    fn distribution_uses_nearest_rank() {
        let result = distribution(vec![
            Value::Int(3),
            Value::Null,
            Value::Int(1),
            Value::Int(2),
        ]);
        assert_eq!(result["samples"], Value::Int(3));
        assert_eq!(result["p50"], Value::Int(2));
        assert_eq!(result["p99"], Value::Int(3));
        assert_eq!(distribution(Vec::new()), Value::Null);
        assert_eq!(key(&Value::Float(2.0)), key(&Value::Int(2)));
        assert_eq!(json_key(&list![1].items()[0]), "1");
    }
}
