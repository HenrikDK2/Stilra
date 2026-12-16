//! Frame distributions and ranked findings from the compositor export.

mod findings;
mod surfaces;

use crate::events::Applied;
use crate::json::{Value, repr_f64};
use crate::num::cmp;
use crate::obj;
use findings::{deadline_findings, stage_findings};
use std::collections::HashMap;

pub(crate) use findings::missed_time;
pub use surfaces::Source;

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

    // perf-ok: stable order matters (ties keep input order)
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

/// Report key `findings`, plus the `(surface_id, app_id)` rows other sections look names up in.
pub fn summarize_frames(frames: &[Value], applied: &Applied) -> (Vec<Value>, Value) {
    let mut outputs = Groups::new();

    for frame in frames {
        outputs.push(&frame["output"], frame);
    }

    let mut findings = Vec::new();

    for (output, rows) in &outputs.rows {
        deadline_findings(output, rows, &mut findings);
        let compose = distribution(rows.iter().map(|row| row["stages_ns"]["compose"].clone()));
        stage_findings(output, rows, &compose, &mut findings);
    }

    // perf-ok: stable order matters (ties keep input order)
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

    (findings, surfaces::surface_apps(frames, applied))
}

#[cfg(test)]
mod tests;
