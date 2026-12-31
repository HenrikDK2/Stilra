//! Small, identity-checked memory snapshots around dump work; periodic sampling reuses readers.

use super::read::{PROC, counters, fields, number_of, read};
use crate::json::{Dict, Value};
use crate::obj;
use std::path::Path;

const PROCESS_FIELDS: [&str; 9] = [
    "process_start_ticks",
    "rss_kib",
    "pss_kib",
    "private_kib",
    "shared_kib",
    "swap_kib",
    "swap_pss_kib",
    "minor_faults",
    "major_faults",
];

fn pressure_rows(text: &str) -> Dict {
    let mut rows = Dict::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let Some(kind) = words.next() else { continue };
        let mut stalls = Dict::new();
        for pair in words {
            let Some((key, value)) = pair.split_once('=') else {
                continue;
            };
            let parsed: Value = if key == "total" {
                value.parse::<i64>().ok().filter(|value| *value >= 0).into()
            } else {
                value
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite() && *value >= 0.0)
                    .into()
            };
            stalls.insert(key, parsed);
        }
        rows.insert(kind, stalls);
    }
    rows
}

pub(super) fn pressure(root: &Path, resources: &[&str]) -> Dict {
    let mut pressure = Dict::new();
    for resource in resources {
        for (kind, fields) in pressure_rows(&read(&root.join("pressure").join(resource))) {
            pressure.insert(format!("{resource}_{kind}"), fields);
        }
    }
    pressure
}

fn swap_counters(text: &str) -> Dict {
    let mut result = Dict::new();
    for key in ["pswpin", "pswpout"] {
        let value = text
            .lines()
            .find_map(|line| {
                let mut words = line.split_whitespace();
                (words.next()? == key)
                    .then(|| words.next()?.parse::<i64>().ok())
                    .flatten()
            })
            .filter(|value| *value >= 0);
        result.insert(key, value);
    }
    result
}

pub(super) fn system_memory(root: &Path) -> (Dict, Dict) {
    let memory = fields(&root.join("meminfo"));
    let selected = ["MemAvailable", "SwapTotal", "SwapFree"]
        .into_iter()
        .map(|key| (key.to_owned(), number_of(&memory, key)))
        .collect();
    (selected, swap_counters(&read(&root.join("vmstat"))))
}

fn host(root: &Path) -> Value {
    let (memory, swap) = system_memory(root);
    let psi = pressure(root, &["memory", "io"]);
    let from = |dict: &Dict, key| dict.get(key).cloned().unwrap_or_default();
    let total = |key| {
        psi.get(key)
            .map(|row| row["total"].clone())
            .unwrap_or_default()
    };
    obj! {
        "mem_available_kib" => from(&memory, "MemAvailable"),
        "swap_total_kib" => from(&memory, "SwapTotal"),
        "swap_free_kib" => from(&memory, "SwapFree"),
        "swap_in_pages" => from(&swap, "pswpin"),
        "swap_out_pages" => from(&swap, "pswpout"),
        "memory_some_us" => total("memory_some"),
        "memory_full_us" => total("memory_full"),
        "io_some_us" => total("io_some"),
        "io_full_us" => total("io_full"),
    }
}

fn process(before: Option<&Dict>, memory: &Dict, after: Option<&Dict>) -> Value {
    let stable = before.zip(after).filter(|(first, last)| {
        first
            .get("started")
            .is_some_and(|start| !start.is_null() && Some(start) == last.get("started"))
    });
    let field = |key| stable.map_or(Value::Null, |_| number_of(memory, key));
    let pair = |first, second| -> Value {
        field(first)
            .as_i64()
            .zip(field(second).as_i64())
            .and_then(|(first, second)| first.checked_add(second))
            .into()
    };
    let stat = |key| {
        stable
            .and_then(|(_, stat)| stat.get(key))
            .cloned()
            .unwrap_or_default()
    };
    obj! {
        "process_start_ticks" => stat("started"),
        "rss_kib" => field("Rss"), "pss_kib" => field("Pss"),
        "private_kib" => pair("Private_Clean", "Private_Dirty"),
        "shared_kib" => pair("Shared_Clean", "Shared_Dirty"),
        "swap_kib" => field("Swap"), "swap_pss_kib" => field("SwapPss"),
        "minor_faults" => stat("minor_faults"), "major_faults" => stat("major_faults"),
        "identity_error" => if stable.is_some() { Value::Null }
            else if before.is_some() && after.is_some() { "process identity changed during checkpoint".into() }
            else { "process stat unavailable or malformed".into() },
    }
}

/// No memory-sample command, full smaps, thread table or fdinfo reads.
pub fn checkpoint(pid: i64) -> Value {
    checkpoint_at(Path::new(PROC), pid)
}

fn checkpoint_at(root: &Path, pid: i64) -> Value {
    let start = stilra_sys::time::monotonic_ns();
    let target = root.join(pid.to_string());
    let before = counters(&target);
    let memory = fields(&target.join("smaps_rollup"));
    let host = host(root);
    let after = counters(&target);
    let mut snapshot = process(before.as_ref(), &memory, after.as_ref());
    snapshot.set("pid", pid);
    snapshot.set("host", host);
    snapshot.set("read_start_ns", start);
    snapshot.set("read_end_ns", stilra_sys::time::monotonic_ns());
    for key in [
        "owner_checkpoint",
        "owner_error",
        "owner_request_start_ns",
        "owner_request_end_ns",
    ] {
        snapshot.set(key, Value::Null);
    }
    snapshot
}

/// Availability describes the observations, not the size or cause of the memory change.
pub fn dump_pair(before: Value, after: Value) -> Value {
    let observed = |sample: &Value| PROCESS_FIELDS.iter().any(|key| !sample[*key].is_null());
    let complete = |sample: &Value| {
        PROCESS_FIELDS.iter().all(|key| !sample[*key].is_null())
            && sample["host"].entries().count() == 9
            && sample["host"].entries().all(|(_, value)| !value.is_null())
    };
    let same = !before["process_start_ticks"].is_null()
        && before["process_start_ticks"] == after["process_start_ticks"]
        && before["pid"] == after["pid"];
    let status = if same && complete(&before) && complete(&after) {
        "complete"
    } else if observed(&before) || observed(&after) {
        "partial"
    } else {
        "unavailable"
    };
    obj! { "status" => status, "before" => before, "after" => after }
}

#[cfg(test)]
mod tests;
