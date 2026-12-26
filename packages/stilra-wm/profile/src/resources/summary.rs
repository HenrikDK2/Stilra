//! `summarize_resources`: idle periods and the wake sources inside them.

use super::{Key, identity, intervals, py_sum};

use crate::json::{Dict, Value};
use crate::{num, obj};
use std::collections::HashMap;

const IDLE_GAP_NS: i64 = 2_000_000_000;

/// Periods without a frame. `partial` frame rows leave out the oldest frames, so nothing is
/// known about the time before the first row.
fn spans_idle(frames: &[Value], begin: i64, end: i64, partial: bool) -> Vec<(i64, i64)> {
    let markers: Vec<_> = frames
        .iter()
        .filter_map(|row| {
            row["presented_ns"]
                .as_i64()
                .filter(|n| *n > 0)
                .or_else(|| row["frame_ns"].as_i64().filter(|n| *n > 0))
        })
        .collect();
    if markers.is_empty() {
        return Vec::new();
    }
    let mut stamps: Vec<i64> = markers
        .into_iter()
        .filter(|stamp| begin < *stamp && *stamp < end)
        .collect();
    stamps.sort_unstable();
    let mut edges: Vec<i64> = (!partial).then_some(begin).into_iter().collect();
    edges.extend(stamps);
    edges.push(end);

    edges
        .windows(2)
        .filter(|pair| pair[1] - pair[0] >= IDLE_GAP_NS)
        .map(|pair| (pair[0], pair[1]))
        .collect()
}

fn inside(idle: &[(i64, i64)], begin: i64, end: i64) -> bool {
    idle.iter()
        .any(|(start, stop)| begin >= *start && end <= *stop)
}

/// Growth of `field` per second over all rows, times `multiplier`.
fn rate(rows: &[Value], field: &str, multiplier: i64) -> Value {
    let observed: Vec<&Value> = rows.iter().filter(|row| !row[field].is_null()).collect();
    let seconds = py_sum(observed.iter().map(|row| &row["seconds"]));

    if !seconds.truthy() {
        return Value::Null;
    }

    let total = py_sum(observed.iter().map(|row| &row[field]));

    num::div(&num::mul(&Value::Int(multiplier), &total), &seconds)
}

/// Mean wait for a CPU per time slice.
fn mean_runqueue_ns(rows: &[Value]) -> Value {
    let matched: Vec<&Value> = rows
        .iter()
        .filter(|row| !row["scheduled"].is_null() && !row["runqueue_ns"].is_null())
        .collect();
    let scheduled = py_sum(matched.iter().map(|row| &row["scheduled"]));

    if !scheduled.truthy() {
        return Value::Null;
    }

    num::div(
        &py_sum(matched.iter().map(|row| &row["runqueue_ns"])),
        &scheduled,
    )
}

/// Insertion-ordered map keyed by process identity.
struct Ordered<T> {
    index: HashMap<Key, usize>,
    rows: Vec<(Key, T)>,
}

impl<T> Ordered<T> {
    fn new() -> Self {
        Self {
            index: HashMap::new(),
            rows: Vec::new(),
        }
    }

    fn slot(&mut self, key: Key, default: impl FnOnce() -> T) -> &mut T {
        let next = self.rows.len();
        let position = *self.index.entry(key).or_insert(next);

        if position == next {
            self.rows.push((key, default()));
        }

        &mut self.rows[position].1
    }
}

/// Stable sort by `-(row[field] or 0)`.
fn sort_descending(rows: &mut [Value], field: &str) {
    // perf-ok: stable order matters (ties keep input order)
    rows.sort_by(|left, right| {
        (-left[field].f())
            .partial_cmp(&-right[field].f())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

/// Key merged into the report data (`idle`). `partial`: `frames` holds only the newest frames.
pub fn summarize_resources(
    samples: &[Value],
    frames: &[Value],
    ticks: &Value,
    partial: bool,
) -> Dict {
    let mut dict = Dict::new();

    let (Some(first), Some(last)) = (samples.first(), samples.last()) else {
        dict.insert(
            "idle",
            obj! {
                "periods" => Value::List(Vec::new()),
                "sources" => Value::List(Vec::new()),
            },
        );
        return dict;
    };

    let idle = spans_idle(frames, first["mono_ns"].i(), last["mono_ns"].i(), partial);
    let mut latest: HashMap<Key, &Value> = HashMap::new();

    for process in samples
        .iter()
        .flat_map(|sample| sample["processes"].items())
    {
        latest.insert(identity(process), process);
    }

    let mut idle_profiles: Ordered<Vec<Value>> = Ordered::new();

    for interval in intervals(samples, ticks) {
        if inside(&idle, interval.start, interval.end) {
            for (process, counters) in interval.rows {
                idle_profiles
                    .slot(identity(process), Vec::new)
                    .push(counters);
            }
        }
    }

    let mut sources: Vec<Value> = idle_profiles
        .rows
        .iter()
        .map(|(key, rows)| {
            let process = latest.get(key).copied().unwrap_or(&Value::Null);
            obj! {
                "pid" => &process["pid"],
                "started" => &process["started"],
                "name" => &process["name"],
                "wakeups_per_s" => rate(rows, "voluntary", 1),
                "mean_runqueue_ns_per_schedule" => mean_runqueue_ns(rows),
            }
        })
        .collect();
    sort_descending(&mut sources, "wakeups_per_s");
    let periods: Vec<Value> = idle
        .iter()
        .map(|(start, end)| obj! { "start_ns" => *start, "end_ns" => *end })
        .collect();
    dict.insert("idle", obj! { "periods" => periods, "sources" => sources });

    dict
}

#[test]
fn unpresented_frame_interrupts_idle_gap() {
    let frames = [obj! {"presented_ns"=>1}, obj! {"frame_ns"=>1500000000}];
    assert!(spans_idle(&frames, 0, 3_000_000_000, false).is_empty());
}
