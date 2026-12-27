//! Validate the single memory snapshot a stress capture takes between its two dump checkpoints.

use crate::ensure;
use crate::jv::{Field, check, interval, parse_file, s, show};
use crate::memory::{CLOCK, Process, identity};
use std::path::{Path, PathBuf};
use stilra_tool_common::Result;
use stilra_tool_common::json::Json;

const WINDOWS: [&str; 6] = [
    "gauges",
    "pre_copy",
    "kernel",
    "heap_rollup",
    "allocator",
    "heap_sites",
];
const ALLOCATOR_FIELDS: [&str; 5] = [
    "system_bytes",
    "in_use_bytes",
    "free_bytes",
    "mapped_bytes",
    "releasable_bytes",
];

fn windows(raw: &Json, reported: &Json, capture: &Json) -> Result<()> {
    let dump = capture.at("dump_memory")?;
    let mut previous = dump.at("before")?.at("read_end_ns")?.uint()?;

    for name in WINDOWS {
        let observed = if name == "pre_copy" {
            raw.at("pre_copy")?
        } else {
            raw.at("observation_windows")?.at(name)?
        };
        let (start, end) = interval(observed, "sample_start_ns", "sample_end_ns")?;
        ensure!(
            previous <= start,
            "{name} starts at {start} before {previous}"
        );
        ensure!(
            interval(reported.at("windows")?.at(name)?, "start_ns", "end_ns")? == (start, end),
            "{name} window differs"
        );
        previous = end;
    }

    ensure!(
        previous <= dump.at("after")?.at("read_start_ns")?.uint()?,
        "snapshot after dump: {}",
        show(raw)
    );

    Ok(())
}

fn measurements(raw: &Json, reported: &Json) -> Result<()> {
    ensure!(
        raw.at("late_heap")?.at("pss_kib").is_ok(),
        "late heap lacks pss: {}",
        show(raw)
    );
    ensure!(
        raw.at("pre_copy")?.at("heap")?.at("pss_kib").is_ok(),
        "pre-copy heap lacks pss: {}",
        show(raw)
    );
    let measured = reported.at("measurements")?;
    ensure!(
        measured.at("heap")?.at("pss_kib").is_ok(),
        "reported heap lacks pss: {}",
        show(reported)
    );
    let allocator = measured.at("allocator")?;
    ensure!(
        ALLOCATOR_FIELDS
            .iter()
            .all(|field| allocator.at(field).is_ok()),
        "allocator fields: {}",
        show(allocator)
    );

    for (group, late) in [
        ("heap", raw.at("late_heap")?),
        ("allocator", raw.at("allocator")?),
    ] {
        let first = raw.at("pre_copy")?.at(group)?;

        for (field, row) in measured.at(group)?.fields() {
            let (begin, end) = (first.at(field)?, late.at(field)?);

            for value in [begin, end] {
                if !value.is_null() {
                    value.uint()?;
                }
            }

            ensure!(
                row.at("begin")? == begin && row.at("end")? == end,
                "bounds of {field}: {}",
                show(row)
            );
            let (state, difference) = match (begin.as_f64(), end.as_f64()) {
                (Some(first), Some(last)) => ("observed", Json::Num(last - first)),
                _ => ("unavailable", Json::Null),
            };
            check(row, "status", &s(state))?;
            check(row, "delta", &difference)?;
        }
    }

    Ok(())
}

pub fn memory_snapshot(directory: &Path, capture: &Json, reported: &Json) -> Result<PathBuf> {
    let path = directory.join("memory.snapshot.json");
    let raw = parse_file(&path)?;
    ensure!(
        raw.at("schema_version")?.uint()? == 1,
        "snapshot schema: {}",
        show(&raw)
    );
    check(&raw, "clock_domain", &s(CLOCK))?;
    identity(
        &raw,
        Process {
            pid: capture.at("wm_pid")?.uint()?,
            started: capture.at("process_start_ticks")?.uint()?,
        },
    )?;
    check(reported, "status", &s("observed"))?;
    check(reported, "identity_status", &s("matched"))?;
    windows(&raw, reported, capture)?;
    measurements(&raw, reported)?;

    Ok(path)
}

#[test]
fn unavailable_measurements_need_explicit_nulls() {
    let metric = Json::Obj(vec![
        ("begin".into(), Json::Null),
        ("end".into(), Json::Null),
        ("status".into(), s("unavailable")),
        ("delta".into(), Json::Null),
    ]);
    let group = |fields: &[&str], value: &Json| {
        Json::Obj(
            fields
                .iter()
                .map(|name| (String::from(*name), value.clone()))
                .collect(),
        )
    };
    let sample = |value: &Json| {
        Json::Obj(vec![
            ("heap".into(), group(&["pss_kib"], value)),
            ("allocator".into(), group(&ALLOCATOR_FIELDS, value)),
        ])
    };
    let report = Json::Obj(vec![("measurements".into(), sample(&metric))]);
    let raw = |fields: &[&str]| {
        Json::Obj(vec![
            ("pre_copy".into(), sample(&Json::Null)),
            ("late_heap".into(), group(&["pss_kib"], &Json::Null)),
            ("allocator".into(), group(fields, &Json::Null)),
        ])
    };

    measurements(&raw(&ALLOCATOR_FIELDS), &report).unwrap();
    assert!(measurements(&raw(&ALLOCATOR_FIELDS[1..]), &report).is_err());
}
