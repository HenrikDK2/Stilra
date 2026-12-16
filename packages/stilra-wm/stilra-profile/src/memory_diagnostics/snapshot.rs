//! Keep the dump's distinct observation windows visible, including legacy captures.

use super::checkpoint::{identity, matches_capture, measurement, uint, window, window_value};
use super::input::{self, CLOCK};
use super::owner_input::ALLOCATOR;
use super::unavailable;
use crate::json::{Dict, Value};
use crate::obj;
use std::path::Path;

const HEAP: [&str; 7] = [
    "pss_kib",
    "rss_kib",
    "pss_anon_kib",
    "pss_file_kib",
    "pss_shmem_kib",
    "swap_kib",
    "swap_pss_kib",
];

pub(super) fn parse(raw: &Value, capture: &Value) -> Value {
    let paired = uint(&raw["schema_version"]) == Some(1)
        && raw["clock_domain"].s() == CLOCK
        && identity(raw, "process_start_ticks").is_some_and(|id| matches_capture(id, capture));
    let before = window(&raw["pre_copy"], "sample_start_ns", "sample_end_ns");
    let mut windows = Dict::new();
    windows.insert("pre_copy", window_value(before));
    for field in ["gauges", "kernel", "heap_rollup", "allocator", "heap_sites"] {
        windows.insert(
            field,
            window_value(window(
                &raw["observation_windows"][field],
                "sample_start_ns",
                "sample_end_ns",
            )),
        );
    }
    let mut measurements = Dict::new();
    for (group, fields, timing) in [
        ("heap", HEAP.as_slice(), "heap_rollup"),
        ("allocator", ALLOCATOR.as_slice(), "allocator"),
    ] {
        let last = window(
            &raw["observation_windows"][timing],
            "sample_start_ns",
            "sample_end_ns",
        );
        let late = if group == "heap" && !raw["late_heap"].is_null() {
            &raw["late_heap"]
        } else {
            &raw[group]
        };
        let valid = paired
            && (group != "heap" || !raw["late_heap"].is_null())
            && before
                .zip(last)
                .is_some_and(|(first, last)| first.end <= last.start);
        let mut rows = Dict::new();
        for &field in fields {
            rows.insert(
                field,
                measurement(&raw["pre_copy"][group][field], &late[field], false, valid),
            );
        }
        measurements.insert(group, rows);
    }
    obj! {
        "status" => if paired && before.is_some() { "observed" } else { "unpaired" },
        "identity_status" => if paired { "matched" } else { "unavailable_or_mismatched" },
        "windows" => windows,
        "measurements" => measurements,
        "basis" => "Snapshot gauges, kernel maps, heap rollup, allocator and heap sites are separate observations. Pre-copy to late differences are not transient peaks or exact profiler overhead. Legacy unpaired values remain observations only.",
    }
}

pub(super) fn load(directory: &Path, capture: &Value) -> Value {
    match input::read(directory, "memory.snapshot.json") {
        Ok(raw) => parse(&raw, capture),
        Err(reason) => unavailable(reason),
    }
}
