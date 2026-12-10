//! Interval metrics from cumulative process counters (resources.py).

mod summary;

use crate::json::{Dict, Value};
use crate::num;
use std::collections::HashMap;

pub use summary::summarize_resources;

const IO_FIELDS: [&str; 2] = ["read_bytes", "write_bytes"];
const FAULT_FIELDS: [&str; 2] = ["minor_faults", "major_faults"];
const SWITCH_FIELDS: [&str; 4] = ["voluntary", "involuntary", "runqueue_ns", "scheduled"];

/// One sampling interval: `(process, interval row)` for each process seen at both ends.
pub struct Interval<'a> {
    pub start: i64,
    pub end: i64,
    pub rows: Vec<(&'a Value, Value)>,
}

/// Hashable form of a Python `(a, b)` identity tuple of JSON numbers.
pub(crate) type Key = (Option<i128>, Option<i128>);

/// Python `identity(process)`: `(pid, started)`.
pub(crate) fn identity(process: &Value) -> Key {
    (process["pid"].as_i128(), process["started"].as_i128())
}

/// Python `delta(before, after)`.
pub fn delta(before: &Value, after: &Value) -> Value {
    if before.is_null() || after.is_null() || !crate::num::ge(after, before) {
        return Value::Null;
    }

    crate::num::sub(after, before)
}

// TODO dedupe: num::sum (it lacks the float compensation below).
/// Python 3.12+ builtin `sum(values)`: exact integer phase, then Neumaier-compensated floats
/// (integers met after the first float are added uncompensated, as CPython does).
pub(crate) fn py_sum<'a>(values: impl IntoIterator<Item = &'a Value>) -> Value {
    let mut values = values.into_iter();
    let mut integer: i128 = 0;

    let first = loop {
        match values.next() {
            None => return Value::from(integer),
            Some(value @ (Value::Int(_) | Value::Big(_) | Value::Bool(_))) => {
                integer += value.as_i128().unwrap_or(0)
            }
            Some(value) => break value,
        }
    };

    let mut total = integer as f64 + first.f();
    let mut compensation = 0.0;

    for value in values {
        match value {
            Value::Float(number) => {
                let sum = total + number;
                compensation += if total.abs() >= number.abs() {
                    (total - sum) + number
                } else {
                    (number - sum) + total
                };
                total = sum;
            }
            other => total += other.f(),
        }
    }

    if compensation != 0.0 && compensation.is_finite() {
        total += compensation;
    }

    Value::Float(total)
}

/// Python `optional_sum(values)`: the sum of the non-`None` values, `None` when there are none.
pub(crate) fn optional_sum(values: impl IntoIterator<Item = Value>) -> Value {
    let observed: Vec<Value> = values
        .into_iter()
        .filter(|value| !value.is_null())
        .collect();

    if observed.is_empty() {
        Value::Null
    } else {
        py_sum(&observed)
    }
}

fn interval(before: &Value, after: &Value, duration: f64, ticks: &Value) -> Value {
    let threads: HashMap<Key, &Value> = before["threads"]
        .items()
        .iter()
        .map(|row| ((row["tid"].as_i128(), row["started"].as_i128()), row))
        .collect();
    let pairs: Vec<(&Value, &Value)> = after["threads"]
        .items()
        .iter()
        .filter_map(|row| {
            threads
                .get(&(row["tid"].as_i128(), row["started"].as_i128()))
                .map(|previous| (*previous, row))
        })
        .collect();
    let engines = &before["gpu_engine_ns"];
    let gpu_ns = optional_sum(
        after["gpu_engine_ns"]
            .entries()
            .map(|(engine, now)| delta(&engines[engine.as_str()], now)),
    );
    let cpu_ticks = delta(
        &num::add(&before["utime"], &before["stime"]),
        &num::add(&after["utime"], &after["stime"]),
    );
    let user = delta(&before["utime"], &after["utime"]);
    let system = delta(&before["stime"], &after["stime"]);
    let split = !cpu_ticks.is_null() && !user.is_null() && !system.is_null();
    let per_tick = |value: &Value, keep: bool| {
        if keep {
            num::div(value, ticks)
        } else {
            Value::Null
        }
    };

    let mut row = Dict::new();
    row.insert("seconds", duration);
    row.insert("cpu_seconds", per_tick(&cpu_ticks, !cpu_ticks.is_null()));
    row.insert("user_seconds", per_tick(&user, split));
    row.insert("system_seconds", per_tick(&system, split));
    row.insert("gpu_ns", gpu_ns);

    for key in IO_FIELDS {
        row.insert(
            key,
            delta(&before["io_bytes"][key], &after["io_bytes"][key]),
        );
    }

    for key in FAULT_FIELDS {
        row.insert(key, delta(&before[key], &after[key]));
    }

    for key in SWITCH_FIELDS {
        row.insert(
            key,
            optional_sum(
                pairs
                    .iter()
                    .map(|(previous, now)| delta(&previous[key], &now[key])),
            ),
        );
    }

    Value::Dict(row)
}

/// Python `intervals(samples, ticks)`.
pub fn intervals<'a>(samples: &'a [Value], ticks: &Value) -> Vec<Interval<'a>> {
    let mut found = Vec::new();

    for pair in samples.windows(2) {
        let (before, after) = (&pair[0], &pair[1]);
        let processes: HashMap<Key, &Value> = before["processes"]
            .items()
            .iter()
            .map(|process| (identity(process), process))
            .collect();
        let seconds = num::sub(&after["mono_ns"], &before["mono_ns"]).f() / 1e9;

        if seconds <= 0.0 {
            continue;
        }

        let rows = after["processes"]
            .items()
            .iter()
            .filter_map(|process| {
                processes
                    .get(&identity(process))
                    .map(|previous| (process, interval(previous, process, seconds, ticks)))
            })
            .collect();
        found.push(Interval {
            start: before["mono_ns"].i(),
            end: after["mono_ns"].i(),
            rows,
        });
    }

    found
}

/// Python `gpu_memory_regions(process)`: `((device, client, region), bytes)`, resident bytes
/// replacing allocated ones for the same region.
pub(crate) fn gpu_memory_regions(process: &Value) -> Vec<((String, String, String), Value)> {
    let mut totals: Vec<((String, String, String), Value)> = Vec::new();
    let mut resident: Vec<((String, String, String), Value)> = Vec::new();

    for (identity_key, size) in process["gpu_memory_bytes"].entries() {
        let mut parts = identity_key.splitn(3, '/');
        let (Some(device), Some(client), Some(key)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };

        for (prefix, is_resident) in [
            ("drm-memory-", false),
            ("drm-total-", false),
            ("drm-resident-", true),
        ] {
            if let Some(region) = key.strip_prefix(prefix) {
                let destination = if is_resident {
                    &mut resident
                } else {
                    &mut totals
                };
                let slot = (device.to_owned(), client.to_owned(), region.to_owned());
                assign(destination, slot, size.clone());
            }
        }
    }

    for (slot, size) in resident {
        assign(&mut totals, slot, size);
    }

    totals
}

fn assign<K: PartialEq>(rows: &mut Vec<(K, Value)>, key: K, value: Value) {
    match rows.iter_mut().find(|(name, _)| *name == key) {
        Some(row) => row.1 = value,
        None => rows.push((key, value)),
    }
}

/// Python `gpu_memory(process)`.
pub fn gpu_memory(process: &Value) -> Value {
    optional_sum(
        gpu_memory_regions(process)
            .into_iter()
            .map(|(_, size)| size),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_sum_compensates_floats_like_cpython() {
        let tenths = vec![Value::Float(0.1); 10];
        assert_eq!(py_sum(&tenths), Value::Float(1.0));
        assert_eq!(py_sum(&[Value::Int(1), Value::Int(2)]), Value::Int(3));
        assert_eq!(py_sum(&[]), Value::Int(0));
    }

    #[test]
    fn resident_gpu_memory_replaces_allocated() {
        let process = crate::obj! { "gpu_memory_bytes" => crate::obj! {
            "card0/1/drm-memory-vram" => 10,
            "card0/1/drm-resident-vram" => 4,
            "card0/1/drm-total-gtt" => 3,
        } };
        assert_eq!(gpu_memory(&process), Value::Int(7));
    }
}
