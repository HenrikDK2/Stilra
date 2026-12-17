//! Validate RAM evidence from the real HEAD workload in the stress VM.

use crate::ensure;
use crate::jv::{Field, check, interval, parse_file, s, same, show};
use std::path::{Path, PathBuf};
use stilra_tool_common::Result;
use stilra_tool_common::json::Json;

pub const CLOCK: &str = "linux-clock-monotonic";
pub const PROCESS_FIELDS: [&str; 8] = [
    "rss_kib",
    "pss_kib",
    "private_kib",
    "shared_kib",
    "swap_kib",
    "swap_pss_kib",
    "minor_faults",
    "major_faults",
];
pub const HOST_FIELDS: [&str; 9] = [
    "mem_available_kib",
    "swap_total_kib",
    "swap_free_kib",
    "swap_in_pages",
    "swap_out_pages",
    "memory_some_us",
    "memory_full_us",
    "io_some_us",
    "io_full_us",
];

#[derive(Clone, Copy)]
pub struct Process {
    pub pid: u64,
    pub started: u64,
}

pub fn identity(row: &Json, process: Process) -> Result<()> {
    ensure!(
        row.at("pid")?.uint()? == process.pid,
        "pid mismatch: {}",
        show(row)
    );
    ensure!(
        row.at("process_start_ticks")?.uint()? == process.started,
        "start mismatch: {}",
        show(row)
    );

    Ok(())
}

pub fn checkpoint(row: &Json, process: Process) -> Result<(u64, u64)> {
    identity(row, process)?;
    ensure!(
        row.at("identity_error")?.is_null(),
        "identity error: {}",
        show(row)
    );

    for (fields, values) in [
        (&PROCESS_FIELDS[..], row),
        (&HOST_FIELDS[..], row.at("host")?),
    ] {
        for field in fields {
            let value = values.at(field)?;

            if !value.is_null() {
                value.uint()?;
            }
        }
    }

    ensure!(row.at("pss_kib")?.uint()? > 0, "no pss: {}", show(row));

    interval(row, "read_start_ns", "read_end_ns")
}

fn delta(value: &Json, begin: &Json, end: &Json, field: &str) -> Result<()> {
    ensure!(
        value.at("begin")? == begin && value.at("end")? == end,
        "bounds: {}",
        show(value)
    );

    match (begin.as_f64(), end.as_f64()) {
        (Some(first), Some(last)) => {
            check(value, "status", &s("observed"))?;
            ensure!(
                value.at("delta")?.as_f64() == Some(last - first),
                "delta: {}",
                show(value)
            );
            let monotonic = ["faults", "_pages", "_us"]
                .iter()
                .any(|suffix| field.ends_with(suffix));
            ensure!(
                !monotonic || last >= first,
                "went backwards: {}",
                show(value)
            );
        }
        _ => {
            check(value, "status", &s("unavailable"))?;
            ensure!(
                value.at("delta")?.is_null(),
                "delta of missing: {}",
                show(value)
            );
        }
    }

    Ok(())
}

pub fn comparison(row: &Json, before: &Json, after: &Json, process: Process) -> Result<()> {
    identity(row, process)?;
    check(row, "status", &s("observed"))?;
    check(row, "identity_status", &s("matched"))?;
    check(row, "time_status", &s("ordered"))?;

    for (key, raw) in [("before_window", before), ("after_window", after)] {
        let window = interval(row.at(key)?, "start_ns", "end_ns")?;
        ensure!(
            window
                == (
                    raw.at("read_start_ns")?.uint()?,
                    raw.at("read_end_ns")?.uint()?
                ),
            "{key}: {}",
            show(row)
        );
    }

    let groups = [
        ("process", &PROCESS_FIELDS[..], before, after),
        (
            "host",
            &HOST_FIELDS[..],
            before.at("host")?,
            after.at("host")?,
        ),
    ];

    for (group, fields, first, last) in groups {
        for field in fields {
            delta(
                row.at(group)?.at(field)?,
                first.at(field)?,
                last.at(field)?,
                field,
            )?;
        }
    }

    Ok(())
}

pub fn memory_evidence(directory: &Path, report: &Json, expected: &[&str]) -> Result<Vec<PathBuf>> {
    let mut paths: Vec<PathBuf> = [
        "capture.json",
        "memory-diagnostics.json",
        "memory-diagnostics.md",
    ]
    .iter()
    .map(|name| directory.join(name))
    .collect();
    let capture = parse_file(&paths[0])?;
    ensure!(
        capture.at("schema_version")?.uint()? == 1,
        "capture schema: {}",
        show(&capture)
    );
    check(&capture, "clock_domain", &s(CLOCK))?;
    let process = Process {
        pid: capture.at("wm_pid")?.uint()?,
        started: capture.at("process_start_ticks")?.uint()?,
    };
    ensure!(process.pid > 0, "no pid: {}", show(&capture));
    let diagnostics = parse_file(&paths[1])?;
    ensure!(
        diagnostics.at("schema_version")?.uint()? == 1,
        "diagnostics schema"
    );
    check(&diagnostics, "clock_domain", &s(CLOCK))?;
    ensure!(
        same(report.at("memory")?.at("phase_diagnostics")?, &diagnostics),
        "report memory differs from diagnostics"
    );
    let markdown = std::fs::read_to_string(&paths[2])
        .map_err(|error| format!("{}: {error}", paths[2].display()))?;
    ensure!(!markdown.trim().is_empty(), "empty {}", paths[2].display());
    let (phase_paths, last_owner) =
        crate::memory_phases::memory_phases(directory, &capture, &diagnostics, expected)?;
    let dump = capture.at("dump_memory")?;
    ensure!(
        matches!(dump.at("status")?.text()?, "complete" | "partial"),
        "dump: {}",
        show(dump)
    );
    let first = checkpoint(dump.at("before")?, process)?;
    let last = checkpoint(dump.at("after")?, process)?;
    ensure!(
        last_owner <= first.0 && first.1 <= last.0,
        "dump checkpoints out of order: {}",
        show(dump)
    );
    check(diagnostics.at("dump")?, "status", dump.at("status")?)?;
    comparison(
        diagnostics.at("dump")?.at("checkpoints")?,
        dump.at("before")?,
        dump.at("after")?,
        process,
    )?;
    paths.push(crate::memory_snapshot::memory_snapshot(
        directory,
        &capture,
        diagnostics.at("snapshot")?,
    )?);
    paths.extend(phase_paths);

    Ok(paths)
}
