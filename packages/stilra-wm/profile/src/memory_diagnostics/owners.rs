//! Retained owner changes are compared only within one measurement basis.

use super::checkpoint::{measurement, uint};
use super::input::TOP;
use super::owner_input::{self, ALLOCATOR, Key, Owner, PROFILER};
use crate::json::{Dict, Value};
use crate::obj;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

fn summary(owner: &Result<Owner, &'static str>) -> Value {
    owner.as_ref().map_or_else(
        |reason| obj! { "status" => "unavailable", "reason" => *reason },
        Owner::summary,
    )
}

fn changed_generation(key: &Key, first: &Owner, last: &Owner) -> bool {
    if key.kind != "surface" {
        return false;
    }
    match (
        first.generations.get(&key.id),
        last.generations.get(&key.id),
    ) {
        (Some(Some(first)), Some(Some(last))) => first != last,
        (Some(_), Some(_)) => true,
        _ => false,
    }
}

fn missing_as_zero(key: &Key, owner: &Owner) -> bool {
    owner.complete
        && key.basis != "driver_estimate"
        && !owner.gauges.keys().any(|other| {
            other.name == key.name
                && other.kind == key.kind
                && other.id == key.id
                && other.basis != key.basis
        })
}

fn changes(first: &Owner, last: &Owner, valid: bool) -> (Vec<Value>, usize, usize) {
    let keys: BTreeSet<_> = first.gauges.keys().chain(last.gauges.keys()).collect();
    let mut positive = Vec::new();
    let (mut unavailable, mut compared) = (0, 0);
    for key in keys {
        let before = first.gauges.get(key);
        let after = last.gauges.get(key);
        let absent_zero = (before.is_none() || after.is_none())
            && missing_as_zero(key, first)
            && missing_as_zero(key, last);
        let value = |row: Option<&Value>| {
            row.and_then(|row| uint(&row["bytes"]))
                .or_else(|| absent_zero.then_some(0))
        };
        let delta = value(before)
            .zip(value(after))
            .filter(|_| valid && !changed_generation(key, first, last))
            .map(|(before, after)| i128::from(after) - i128::from(before));
        let Some(delta) = delta else {
            unavailable += 1;
            continue;
        };
        compared += 1;
        if delta > 0 {
            let mut row = after.or(before).cloned().unwrap_or_default();
            row.set("begin_bytes", value(before));
            row.set("end_bytes", value(after));
            row.set("delta_bytes", delta);
            row.set("missing_row_as_zero", before.is_none() || after.is_none());
            positive.push(row);
        }
    }
    // perf-ok: stable order matters (ties keep input order)
    positive.sort_by_key(|row| std::cmp::Reverse(uint(&row["delta_bytes"]).unwrap_or(0)));
    (positive, compared, unavailable)
}

fn scalars(first: Option<&Owner>, last: Option<&Owner>, valid: bool) -> Value {
    let mut result = Dict::new();
    for (group, fields) in [
        ("allocator", ALLOCATOR.as_slice()),
        ("profiler", PROFILER.as_slice()),
    ] {
        let mut rows = Dict::new();
        for &field in fields {
            let before = first.map_or(&Value::Null, |owner| &owner.scalars[group][field]);
            let after = last.map_or(&Value::Null, |owner| &owner.scalars[group][field]);
            rows.insert(field, measurement(before, after, false, valid));
        }
        result.insert(group, rows);
    }
    Value::Dict(result)
}

// Within one checkpoint each (category, basis, surface) is unique by construction.
fn surface_groups(owner: &Owner) -> Value {
    let mut groups = BTreeMap::<_, (usize, i128)>::new();
    for (key, row) in &owner.gauges {
        if key.kind != "surface" {
            continue;
        }
        let lazy = match row["lazy"] {
            Value::Bool(true) => "lazy",
            Value::Bool(false) => "non-lazy",
            _ => "unknown",
        };
        let group = groups.entry((&key.name, &key.basis, lazy)).or_default();
        group.0 += 1;
        group.1 += i128::from(uint(&row["bytes"]).expect("validated owner bytes"));
    }
    let mut rows: Vec<_> = groups
        .into_iter()
        .map(|((name, basis, state), (count, bytes))| {
            obj! {
                "name" => name.as_str(), "basis" => basis.as_str(), "state" => state,
                "surfaces" => count, "bytes" => bytes,
            }
        })
        .collect();
    // perf-ok: stable order matters (ties keep input order)
    rows.sort_by_key(|row| std::cmp::Reverse(row["bytes"].as_i128()));
    let omitted = rows.len().saturating_sub(TOP);
    rows.truncate(TOP);
    obj! {
        "status" => if owner.complete {"complete"} else {"partial"},
        "rows" => rows, "groups_omitted" => omitted, "visibility" => "unknown",
    }
}

pub(super) fn compare(directory: &Path, before: &Value, after: &Value, capture: &Value) -> Value {
    let first = owner_input::load(directory, before, capture);
    let last = owner_input::load(directory, after, capture);
    let valid = first
        .as_ref()
        .ok()
        .zip(last.as_ref().ok())
        .is_some_and(|(first, last)| {
            first.identity == last.identity && first.window.end <= last.window.start
        });
    let (mut positive, compared, unavailable) =
        first.as_ref().ok().zip(last.as_ref().ok()).map_or_else(
            || (Vec::new(), 0, 0),
            |(first, last)| changes(first, last, valid),
        );
    let omitted = positive.len().saturating_sub(TOP);
    positive.truncate(TOP);
    let mut surfaces: Vec<_> = last
        .as_ref()
        .ok()
        .into_iter()
        .flat_map(|owner| owner.gauges.iter())
        .filter(|(key, _)| key.kind == "surface")
        .map(|(_, row)| row.clone())
        .collect();
    // perf-ok: stable order matters (ties keep input order)
    surfaces.sort_by_key(|row| std::cmp::Reverse(uint(&row["bytes"]).unwrap_or(0)));
    let surfaces_omitted = surfaces.len().saturating_sub(TOP);
    surfaces.truncate(TOP);
    obj! {
        "status" => if valid { "observed" } else { "unavailable" },
        "before" => summary(&first), "after" => summary(&last),
        "compared_rows" => compared, "unavailable_deltas" => unavailable,
        "largest_positive_changes" => positive, "positive_changes_omitted" => omitted,
        "current_surface_groups" => last.as_ref().ok().map(surface_groups),
        "largest_current_surfaces" => surfaces, "current_surface_rows_omitted" => surfaces_omitted,
        "scalars" => scalars(first.as_ref().ok(), last.as_ref().ok(), valid),
        "basis" => "Overlapping categories are not summed; allocation and driver bytes are not subtracted from RSS. Changed or unknown surface generations are not compared.",
    }
}
