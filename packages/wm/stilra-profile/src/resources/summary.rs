//! `summarize_resources`: per-process totals, peaks and idle wake sources (resources.py).

use super::{
    FAULT_FIELDS, IO_FIELDS, Key, delta, gpu_memory, identity, intervals, optional_sum, py_sum,
};

use crate::json::{Dict, Value};
use crate::{num, obj};
use std::collections::HashMap;

const IDLE_GAP_NS: i64 = 2_000_000_000;

/// Python `spans_idle(frames, begin, end)`: `(basis, periods)`.
fn spans_idle(frames: &[Value], begin: i64, end: i64) -> (Value, Vec<(i64, i64)>) {
    let mut markers: Vec<i64> = frames
        .iter()
        .filter(|row| row["presented_ns"].truthy())
        .map(|row| row["presented_ns"].i())
        .collect();
    let mut basis = "presentation";

    if markers.is_empty() {
        markers = frames
            .iter()
            .filter(|row| row["frame_ns"].truthy())
            .map(|row| row["frame_ns"].i())
            .collect();
        basis = "frame generation";

        if markers.is_empty() {
            return (Value::Null, Vec::new());
        }
    }

    let mut stamps: Vec<i64> = markers
        .into_iter()
        .filter(|stamp| begin < *stamp && *stamp < end)
        .collect();
    stamps.sort_unstable();
    let mut edges = vec![begin];
    edges.extend(stamps);
    edges.push(end);
    let periods = edges
        .windows(2)
        .filter(|pair| pair[1] - pair[0] >= IDLE_GAP_NS)
        .map(|pair| (pair[0], pair[1]))
        .collect();

    (Value::from(basis), periods)
}

fn inside(idle: &[(i64, i64)], begin: i64, end: i64) -> bool {
    idle.iter()
        .any(|(start, stop)| begin >= *start && end <= *stop)
}

/// Python `rate(rows, field, multiplier)`.
fn rate(rows: &[Value], field: &str, multiplier: i64) -> Value {
    let observed: Vec<&Value> = rows.iter().filter(|row| !row[field].is_null()).collect();
    let seconds = py_sum(observed.iter().map(|row| &row["seconds"]));

    if !seconds.truthy() {
        return Value::Null;
    }

    let total = py_sum(observed.iter().map(|row| &row[field]));

    num::div(&num::mul(&Value::Int(multiplier), &total), &seconds)
}

/// Python `mean_runqueue_ns(rows)`.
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

/// Python `idle_energy(samples, idle)`.
fn idle_energy(samples: &[Value], idle: &[(i64, i64)]) -> Value {
    let available = samples
        .iter()
        .any(|sample| sample["system"]["energy_domains"].truthy());
    let mut readings = Vec::new();

    for pair in samples.windows(2) {
        let (begin, end) = (pair[0]["mono_ns"].i(), pair[1]["mono_ns"].i());

        if end <= begin || !inside(idle, begin, end) {
            continue;
        }

        let current = &pair[1]["system"]["energy_domains"];

        // Python iterates a set intersection (hash order); the old sample's key order is used.
        for (key, earlier) in pair[0]["system"]["energy_domains"].entries() {
            let Some(later) = current.as_dict().and_then(|dict| dict.get(key)) else {
                continue;
            };

            if earlier["name"] != later["name"] {
                continue;
            }

            readings.push(obj! {
                "domain" => key,
                "name" => &later["name"],
                "start_ns" => begin,
                "end_ns" => end,
                "energy_uj" => delta(&earlier["energy_uj"], &later["energy_uj"]),
            });
        }
    }

    obj! {
        "status" => if available { "sampled" } else { "unavailable" },
        "reason" => if available {
            Value::Null
        } else {
            Value::from("no readable powercap energy counter")
        },
        "intervals" => readings,
    }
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

    fn get(&self, key: &Key) -> Option<&T> {
        self.index.get(key).map(|position| &self.rows[*position].1)
    }
}

struct Seen<'a> {
    last: &'a Value,
    first_ns: Value,
    peaks: Dict,
}

fn observe<'a>(samples: &'a [Value]) -> Ordered<Seen<'a>> {
    let mut seen: Ordered<Seen<'a>> = Ordered::new();

    for sample in samples {
        for process in sample["processes"].items() {
            let entry = seen.slot(identity(process), || Seen {
                last: process,
                first_ns: sample["mono_ns"].clone(),
                peaks: Dict::new(),
            });
            entry.last = process;
            let mut metrics: Dict = ["pss_kib", "uss_kib", "rss_kib", "fds"]
                .iter()
                .map(|key| ((*key).to_owned(), process[*key].clone()))
                .collect();
            metrics.extend(
                process["memory_rollup_kib"]
                    .entries()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
            metrics.insert("gpu_memory_bytes", gpu_memory(process));

            for (field, value) in metrics {
                if value.is_null() {
                    continue;
                }

                let peak = entry.peaks.get(&field).cloned().unwrap_or(Value::Int(0));

                let larger = if num::cmp(&value, &peak).is_gt() {
                    value
                } else {
                    peak
                };
                entry.peaks.insert(field, larger);
            }
        }
    }

    seen
}

fn process_row(process: &Value, seen: &Seen, rows: &[Value]) -> Value {
    let mut row = Dict::new();

    for key in ["pid", "started", "name"] {
        row.insert(key, process[key].clone());
    }

    row.insert("first_sample_ns", seen.first_ns.clone());
    row.insert(
        "seconds_observed",
        py_sum(rows.iter().map(|row| &row["seconds"])),
    );
    row.insert("cpu_percent", rate(rows, "cpu_seconds", 100));
    row.insert("user_percent", rate(rows, "user_seconds", 100));
    row.insert("system_percent", rate(rows, "system_seconds", 100));
    row.insert("wakeups_per_s", rate(rows, "voluntary", 1));
    row.insert("involuntary_per_s", rate(rows, "involuntary", 1));
    row.insert(
        "runqueue_ns",
        optional_sum(rows.iter().map(|row| row["runqueue_ns"].clone())),
    );
    row.insert("mean_runqueue_ns_per_schedule", mean_runqueue_ns(rows));

    for field in IO_FIELDS.iter().chain(FAULT_FIELDS.iter()) {
        row.insert(
            *field,
            optional_sum(rows.iter().map(|row| row[*field].clone())),
        );
    }

    row.insert(
        "gpu_ns",
        optional_sum(rows.iter().map(|row| row["gpu_ns"].clone())),
    );
    row.insert("peak", seen.peaks.clone());
    row.insert(
        "gpu_memory_basis",
        "observed_resident_client_accounting_nonexclusive",
    );
    row.insert("gpu_memory_coverage", super::gpu_memory_coverage(process));

    Value::Dict(row)
}

/// Stable sort by `-(row[field] or 0)`.
fn sort_descending(rows: &mut [Value], field: &str) {
    rows.sort_by(|left, right| {
        (-left[field].f())
            .partial_cmp(&-right[field].f())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

/// Keys merged into the report data (`processes`, `idle`).
pub fn summarize_resources(samples: &[Value], frames: &[Value], ticks: &Value) -> Dict {
    let mut dict = Dict::new();

    let (Some(first), Some(last)) = (samples.first(), samples.last()) else {
        dict.insert("processes", Value::List(Vec::new()));
        dict.insert(
            "idle",
            obj! {
                "basis" => Value::Null,
                "periods" => Value::List(Vec::new()),
                "sources" => Value::List(Vec::new()),
                "energy" => idle_energy(&[], &[]),
            },
        );
        return dict;
    };

    let (basis, idle) = spans_idle(frames, first["mono_ns"].i(), last["mono_ns"].i());
    let seen = observe(samples);
    let mut profiles: HashMap<Key, Vec<Value>> = HashMap::new();
    let mut idle_profiles: Ordered<Vec<Value>> = Ordered::new();

    for interval in intervals(samples, ticks) {
        let is_idle = inside(&idle, interval.start, interval.end);

        for (process, counters) in interval.rows {
            let key = identity(process);

            if is_idle {
                idle_profiles.slot(key, Vec::new).push(counters.clone());
            }

            profiles.entry(key).or_default().push(counters);
        }
    }

    let empty = Vec::new();
    let mut processes: Vec<Value> = seen
        .rows
        .iter()
        .map(|(key, entry)| process_row(entry.last, entry, profiles.get(key).unwrap_or(&empty)))
        .collect();
    let mut sources: Vec<Value> = idle_profiles
        .rows
        .iter()
        .map(|(key, rows)| {
            let process = seen.get(key).map_or(&Value::Null, |entry| entry.last);
            obj! {
                "pid" => &process["pid"],
                "started" => &process["started"],
                "name" => &process["name"],
                "wakeups_per_s" => rate(rows, "voluntary", 1),
                "mean_runqueue_ns_per_schedule" => mean_runqueue_ns(rows),
            }
        })
        .collect();
    sort_descending(&mut processes, "cpu_percent");
    sort_descending(&mut sources, "wakeups_per_s");
    let periods: Vec<Value> = idle
        .iter()
        .map(|(start, end)| obj! { "start_ns" => *start, "end_ns" => *end })
        .collect();
    dict.insert("processes", processes);
    dict.insert(
        "idle",
        obj! {
            "basis" => basis,
            "periods" => periods,
            "energy" => idle_energy(samples, &idle),
            "sources" => sources,
        },
    );

    dict
}
