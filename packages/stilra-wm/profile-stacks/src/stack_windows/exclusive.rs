//! CPU samples attributed to the innermost known span per thread.

use super::{THREAD, WINDOWS, end, key, start, valid_span};
use crate::json::{Dict, Value};
use crate::tally::{Ordered, key_of};
use std::collections::HashMap;

fn zero(value: &Value) -> bool {
    matches!(value, Value::Int(0) | Value::Big(0))
}

/// Each CPU sample to one innermost known span, or unattributed.
pub fn exclusive_spans(records: &[Value], evidence: &[Value]) -> Vec<Value> {
    let mut partitions: HashMap<String, Vec<&Value>> = HashMap::new();
    let mut by_thread: Ordered<Vec<&Value>> = Ordered::new();
    let mut coverage: Ordered<(i128, Option<i128>)> = Ordered::new();

    for span in evidence {
        let thread = key(span, &THREAD);
        let kind = span["kind"].s();

        if !WINDOWS.contains(&kind)
            && zero(&span["uncertainty_ns"])
            && valid_span(span)
            && !thread.iter().any(Value::is_null)
        {
            partitions
                .entry(key_of(&Value::List(thread)))
                .or_default()
                .push(span);
        }
    }

    for record in records {
        if record["kind"].s() == "stack-cpu" {
            by_thread
                .entry(Value::List(key(record, &THREAD)), Vec::new)
                .push(record);
        }
    }

    for (thread, mut samples) in by_thread.into_items() {
        let mut spans = partitions.remove(&key_of(&thread)).unwrap_or_default();
        // perf-ok: stable order matters (ties keep input order)
        spans.sort_by_key(|span| start(span));
        let starts: Vec<i128> = spans.iter().map(|span| start(span)).collect();
        let mut active: Vec<&Value> = Vec::new();
        let mut cursor = 0;
        // perf-ok: stable order matters (ties keep input order)
        samples.sort_by_key(|sample| start(sample));

        for sample in samples {
            let timestamp = start(sample);
            let stop = cursor + starts[cursor..].partition_point(|start| *start <= timestamp);
            active.extend(&spans[cursor..stop]);
            cursor = stop;
            active.retain(|span| timestamp < end(span));
            let kind = exclusive_kind(&active);
            let slot = coverage.entry(crate::list![&thread, kind], || (0, Some(0)));
            slot.0 += 1;
            slot.1 = slot.1.and_then(|total| {
                let period = super::int(&sample["args"]["period_ns"]).filter(|n| *n >= 0)?;
                total.checked_add(period)
            });
        }
    }

    coverage
        .iter()
        .map(|(identity, (samples, cpu))| {
            let mut row = Dict::new();

            for (name, value) in THREAD.iter().zip(identity[0].items()) {
                row.insert(*name, value.clone());
            }

            row.insert("exclusive_span_kind", identity[1].clone());
            row.insert("samples", *samples);
            row.insert("estimated_cpu_ns", *cpu);
            Value::Dict(row)
        })
        .collect()
}

fn exclusive_kind(active: &[&Value]) -> Value {
    let Some((winner_index, winner)) = active.iter().enumerate().reduce(|best, row| {
        if row.1["duration_ns"].as_i128() < best.1["duration_ns"].as_i128() {
            row
        } else {
            best
        }
    }) else {
        return Value::Null;
    };
    let duration = |row: &Value| row["duration_ns"].as_i128();
    let nested = active.iter().enumerate().all(|(index, outer)| {
        index == winner_index
            || !(start(outer) > start(winner)
                || end(winner) > end(outer)
                || duration(outer) == duration(winner))
    });

    if nested {
        winner["kind"].clone()
    } else {
        Value::Null
    }
}

#[test]
fn invalid_period_and_boolean_uncertainty_are_unknown() {
    let span = crate::obj! {"pid"=>1,"process_start_ticks"=>1,"tid"=>1,"thread_start_ticks"=>1,"kind"=>"work","timestamp_ns"=>100,"duration_ns"=>100,"uncertainty_ns"=>false};
    let mut cpu = span.clone();
    cpu.set("kind", "stack-cpu");
    cpu.set("args", crate::obj! {"period_ns"=>false});
    let rows = exclusive_spans(&[cpu], std::slice::from_ref(&span));
    assert!(rows[0]["exclusive_span_kind"].is_null());
    assert!(rows[0]["estimated_cpu_ns"].is_null());
}
