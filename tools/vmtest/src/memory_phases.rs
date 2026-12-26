//! Per-phase RAM evidence: owner checkpoints, phase windows and sampled peaks.

use crate::ensure;
use crate::jv::{Field, check, interval, parse_file, s, show};
use crate::memory::{CLOCK, Process, checkpoint, comparison, identity};
use std::path::{Path, PathBuf};
use stilra_tool_common::Result;
use stilra_tool_common::json::Json;

fn owner(directory: &Path, point: &Json, process: Process) -> Result<PathBuf> {
    let number = point.at("owner_checkpoint")?.uint()?;
    ensure!(
        number > 0 && point.at("owner_error")?.is_null(),
        "owner failed: {}",
        show(point)
    );
    let requested = interval(point, "owner_request_start_ns", "owner_request_end_ns")?;
    ensure!(
        point.at("read_end_ns")?.uint()? <= requested.0,
        "owner request early: {}",
        show(point)
    );
    let path = directory.join(format!("memory-stats-{number}.json"));
    let raw = parse_file(&path)?;
    ensure!(
        raw.at("schema_version")?.uint()? == 1 && raw.at("id")?.uint()? == number,
        "bad owner: {}",
        show(&raw)
    );
    check(&raw, "clock_domain", &s(CLOCK))?;
    identity(&raw, process)?;
    let (start, end) = interval(&raw, "sample_start_ns", "sample_end_ns")?;
    ensure!(
        requested.0 <= start && end <= requested.1,
        "sample outside request: {}",
        show(&raw)
    );
    let (gauges, coverage) = (raw.at("gauges")?.list()?, raw.at("coverage")?);
    ensure!(
        !gauges.is_empty() && gauges.len() <= 4096,
        "gauge count: {}",
        show(coverage)
    );
    check(coverage, "status", &s("complete"))?;
    check(coverage, "truncated", &Json::Bool(false))?;
    ensure!(
        coverage.at("emitted_rows")?.uint()? == gauges.len() as u64,
        "rows: {}",
        show(coverage)
    );
    let bytes: Vec<u64> = gauges
        .iter()
        .map(|gauge| gauge.at("bytes")?.uint())
        .collect::<Result<_>>()?;
    ensure!(
        bytes.iter().any(|&value| value > 0),
        "all gauges empty: {}",
        show(&raw)
    );

    Ok(path)
}

fn one_phase(
    directory: &Path,
    phase: &Json,
    row: &Json,
    process: Process,
    previous: u64,
) -> Result<(Vec<PathBuf>, u64)> {
    let (start, end) = interval(phase, "start_ns", "end_ns")?;
    ensure!(start < end, "empty phase: {}", show(row));
    check(row, "status", &s("observed"))?;

    for key in ["name", "start_ns", "end_ns"] {
        ensure!(
            row.at(key)? == phase.at(key)?,
            "{key} differs: {}",
            show(row)
        );
    }

    let (before, after) = (phase.at("before")?, phase.at("after")?);
    let (first, last) = (checkpoint(before, process)?, checkpoint(after, process)?);
    let mut paths = Vec::new();

    for (label, point) in [("before", before), ("after", after)] {
        let saved = owner(directory, point, process)?;
        let reported = row.at("owners")?.at(label)?;
        check(reported, "status", &s("complete"))?;
        let file = saved
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        check(reported, "file", &s(&file))?;
        paths.push(saved);
    }

    let stamp = |point: &Json, key: &str| point.at(key)?.uint();
    let stamps = [
        previous,
        first.0,
        first.1,
        stamp(before, "owner_request_start_ns")?,
        stamp(before, "owner_request_end_ns")?,
        start,
        end,
        last.0,
        last.1,
        stamp(after, "owner_request_start_ns")?,
        stamp(after, "owner_request_end_ns")?,
    ];
    ensure!(
        stamps.is_sorted(),
        "{} stamps out of order: {stamps:?}",
        show(phase.at("name")?)
    );
    comparison(row.at("checkpoints")?, before, after, process)?;
    check(row.at("owners")?, "status", &s("observed"))?;
    peak(row.at("sampled_pss")?, start, end)?;

    Ok((paths, stamps[stamps.len() - 1]))
}

fn peak(peak: &Json, start: u64, end: u64) -> Result<()> {
    if peak.at("sample_count")?.uint()? > 0 {
        check(peak, "status", &s("observed"))?;
        ensure!(peak.at("peak_kib")?.uint()? > 0, "no peak: {}", show(peak));
        let (low, high) = interval(peak, "peak_start_ns", "peak_end_ns")?;
        ensure!(
            start <= low && high <= end,
            "peak outside phase: {}",
            show(peak)
        );
    } else {
        check(peak, "status", &s("unavailable"))?;
        ensure!(
            peak.at("peak_kib")?.is_null(),
            "peak without samples: {}",
            show(peak)
        );
    }

    Ok(())
}

pub fn memory_phases(
    directory: &Path,
    capture: &Json,
    diagnostics: &Json,
    expected: &[&str],
) -> Result<(Vec<PathBuf>, u64)> {
    let path = directory.join("stress.phases.json");
    let raw = parse_file(&path)?;
    let process = Process {
        pid: capture.at("wm_pid")?.uint()?,
        started: capture.at("process_start_ticks")?.uint()?,
    };
    ensure!(
        raw.at("schema_version")?.uint()? == 1,
        "phases schema: {}",
        show(&raw)
    );
    check(&raw, "clock_domain", &s(CLOCK))?;
    ensure!(
        raw.at("wm_pid")?.uint()? == process.pid,
        "phases pid: {}",
        show(&raw)
    );
    let (phases, reported) = (raw.at("phases")?.list()?, diagnostics.at("phases")?);
    let names: Vec<&str> = phases
        .iter()
        .map(|phase| phase.at("name")?.text())
        .collect::<Result<_>>()?;
    ensure!(names == expected, "phase names {names:?}");
    let rows = reported.at("rows")?.list()?;
    check(reported, "status", &s("complete"))?;
    ensure!(
        rows.len() == phases.len(),
        "reported rows: {}",
        show(reported)
    );
    let (mut paths, mut previous) = (vec![path], 0);

    for (phase, row) in phases.iter().zip(rows) {
        let (saved, last) = one_phase(directory, phase, row, process, previous)?;
        paths.extend(saved);
        previous = last;
    }

    let mut unique = paths.clone();
    unique.sort();
    unique.dedup();
    ensure!(unique.len() == paths.len(), "duplicate evidence: {paths:?}");
    let mut found: Vec<PathBuf> = std::fs::read_dir(directory)
        .map_err(|error| error.to_string())?
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            name.starts_with("memory-stats-") && name.ends_with(".json")
        })
        .collect();
    found.sort_unstable();
    let mut owners = paths[1..].to_vec();
    owners.sort_unstable();
    ensure!(owners == found, "owner files {found:?} != {owners:?}");

    Ok((paths, previous))
}
