//! Observed live heap allocations grouped by owning process and stack.

use crate::json::Value;
use crate::obj;
use crate::stack_windows::{IDENTITY, end, key, ranked, stack_names};
use crate::tally::{Counter, Ordered, key_of};
use std::collections::{HashMap, HashSet};

fn zero(value: &Value) -> bool {
    matches!(value, Value::Int(0) | Value::Big(0))
}

/// Observed live allocations by owning process and stack.
pub(super) fn retained(records: &[Value]) -> Value {
    // Rows in insertion order; freeing one clears its slot.
    let mut live: Vec<(Value, Option<&Value>)> = Vec::new();
    let mut slots: HashMap<String, usize> = HashMap::new();
    let mut seen: Vec<String> = Vec::new();
    let mut seen_set: HashSet<String> = HashSet::new();
    let mut invalid: HashSet<String> = HashSet::new();
    let mut events: Vec<&Value> = records
        .iter()
        .filter(|row| matches!(row["kind"].s(), "heap-alloc" | "heap-free"))
        .collect();
    // perf-ok: stable order matters (ties keep input order)
    events.sort_by_key(|row| row["timestamp_ns"].as_i128());

    for row in events {
        let fields = key(row, &[IDENTITY[0], IDENTITY[1], "allocation_id"]);
        let identity = key_of(&Value::List(fields.clone()));
        let size = &row["args"]["bytes"];

        if fields.iter().any(Value::is_null)
            || !zero(&row["uncertainty_ns"])
            || !matches!(row["timestamp_ns"], Value::Int(_) | Value::Big(_))
        {
            invalid.insert(identity);
        } else if row["kind"].s() == "heap-free" {
            let allocation = slots.remove(&identity).and_then(|slot| live[slot].1.take());
            let stamp = row["timestamp_ns"].as_i128().unwrap_or(0);

            if allocation.is_none_or(|allocation| end(allocation) >= stamp) {
                invalid.insert(identity);
            }
        } else if seen_set.contains(&identity)
            || !matches!(size, Value::Int(_) | Value::Big(_))
            || size.as_i128().is_none_or(|n| n <= 0)
        {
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

#[test]
fn exact_large_stamps_and_typed_uncertainty() {
    let at = 9007199254740992_i64;
    let row = |kind: &str, time| obj! {"kind"=>kind,"timestamp_ns"=>time,"uncertainty_ns"=>0,"pid"=>1,"process_start_ticks"=>1,"allocation_id"=>1,"duration_ns"=>0,"args"=>obj!{"bytes"=>1}};
    let mut alloc = row("heap-alloc", at);
    assert_eq!(
        retained(&[row("heap-free", at + 1), alloc.clone()])["observed_lifetimes"].i(),
        1
    );
    alloc.set("uncertainty_ns", false);
    assert_eq!(retained(&[alloc])["invalid_lifetimes"].i(), 1);
}
