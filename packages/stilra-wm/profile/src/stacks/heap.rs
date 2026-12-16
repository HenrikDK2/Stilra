//! Python `retained`: observed live heap allocations grouped by owning process and stack.

use crate::json::Value;
use crate::obj;
use crate::stack_windows::{IDENTITY, end, key, ranked, stack_names};
use crate::tally::{Counter, Ordered, key_of};
use std::collections::{HashMap, HashSet};

fn zero(value: &Value) -> bool {
    matches!(value, Value::Int(0) | Value::Big(0) | Value::Bool(false))
        || matches!(value, Value::Float(number) if *number == 0.0)
}

/// Python `retained(records)`: observed live allocations by owning process and stack.
pub(super) fn retained(records: &[Value]) -> Value {
    // Python `live` dict: rows in insertion order; `pop` clears the slot.
    let mut live: Vec<(Value, Option<&Value>)> = Vec::new();
    let mut slots: HashMap<String, usize> = HashMap::new();
    let mut seen: Vec<String> = Vec::new();
    let mut seen_set: HashSet<String> = HashSet::new();
    let mut invalid: HashSet<String> = HashSet::new();
    let mut events: Vec<&Value> = records
        .iter()
        .filter(|row| matches!(row["kind"].s(), "heap-alloc" | "heap-free"))
        .collect();
    let stamp = |row: &Value| {
        if row.has("timestamp_ns") {
            row["timestamp_ns"].f()
        } else {
            -1.0
        }
    };

    // perf-ok: stable order matters (ties keep input order)
    events.sort_by(|left, right| stamp(left).total_cmp(&stamp(right)));

    for row in events {
        let fields = key(row, &[IDENTITY[0], IDENTITY[1], "allocation_id"]);
        let identity = key_of(&Value::List(fields.clone()));
        let size = &row["args"]["bytes"];

        if fields.iter().any(Value::is_null)
            || !zero(&row["uncertainty_ns"])
            || !row["timestamp_ns"].is_int()
        {
            invalid.insert(identity);
        } else if row["kind"].s() == "heap-free" {
            let allocation = slots.remove(&identity).and_then(|slot| live[slot].1.take());
            let stamp = row["timestamp_ns"].as_i128().unwrap_or(0);

            if allocation.is_none_or(|allocation| end(allocation) >= stamp) {
                invalid.insert(identity);
            }
        } else if seen_set.contains(&identity) || !size.is_int() || size.f() <= 0.0 {
            invalid.insert(identity);
        } else {
            seen_set.insert(identity.clone());
            seen.push(identity.clone());
            slots.insert(identity, live.len());
            live.push((Value::List(fields), Some(row)));
        }
    }

    let mut groups: Ordered<Counter> = Ordered::new();

    for (fields, row) in &live {
        let Some(row) = row else { continue };

        if invalid.contains(&key_of(fields)) {
            continue;
        }

        let owner = Value::List(fields.items()[..2].to_vec());
        groups.entry(owner, Counter::new).add(
            stack_names(row),
            row["args"]["bytes"].as_i128().unwrap_or(0),
        );
    }

    let processes: Vec<Value> = groups
        .iter()
        .map(|(owner, weights)| {
            obj! {
                "pid" => &owner[0],
                "process_start_ticks" => &owner[1],
                "held_bytes" => ranked(weights),
            }
        })
        .collect();
    let observed = seen
        .iter()
        .filter(|identity| !invalid.contains(*identity))
        .count();

    obj! {
        "processes" => processes,
        "invalid_lifetimes" => invalid.len(),
        "observed_lifetimes" => observed,
    }
}
