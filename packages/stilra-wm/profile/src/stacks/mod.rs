//! Join deep stack evidence to monotonic windows and process lifetimes.
//!
//! heaptrack end snapshots are intentionally not read (S12E drops heaptrack support); the
//! `summary.heaptrack` member stays as an empty object for readers of `stacks.evidence.json`.

mod heap;
mod lines;
mod windows;

use crate::diagnostics::{self, Stage as DiagnosticStage};
use crate::events::Analyzer;
use crate::json::{Dict, Style, Value, dumps};
use crate::obj;
use crate::perf::{self, EVENTS, SYNTHETIC_OFFCPU_TIME};
use crate::report::progress::{Progress, Scope, Stage};
use crate::report::{atomic, read_json};
use crate::stack_windows::{exclusive_spans, graphs};
use crate::tally::key_of;
use std::collections::HashSet;
use std::io;
use std::path::Path;

use heap::retained;

/// stacks.ANALYZER kinds.
pub const KINDS: &[&str] = &["key-dispatch", "key-delivery-surface", "client-commit"];

const SCHEMA_VERSION: i64 = 1;
const CLOCK_DOMAIN: &str = "linux-clock-monotonic";
const WINDOW_FIELDS: [&str; 8] = [
    "pid",
    "process_start_ticks",
    "tid",
    "thread_start_ticks",
    "output_id",
    "frame_id",
    "input_id",
    "submit_id",
];

fn record(
    sample: &perf::Sample,
    source: &str,
    started: &Value,
    thread_started: &Value,
    before: &Value,
) -> Value {
    let duration = if source == "off_cpu" {
        sample.period_ns
    } else {
        0
    };
    let frames: Vec<Value> = sample
        .leaf_first
        .iter()
        .rev()
        .map(perf::Frame::to_value)
        .collect();
    let mut row = obj! {
        "kind" => format!("stack-{source}"),
        "pid" => sample.pid,
        "process_start_ticks" => started,
        "tid" => sample.tid,
        "thread_start_ticks" => thread_started,
        "timestamp_ns" => sample.timestamp_ns - duration,
        "args" => obj! {
            "component" => &before["name"],
            "thread" => &sample.name,
            "frames" => frames,
            "period_ns" => sample.period_ns,
        },
    };

    if source == "off_cpu" {
        row.set("duration_ns", duration);
    } else {
        row.set("uncertainty_ns", 0);
    }

    row
}

/// Python `perf_records(directory)`: stack samples inside the attach window, and coverage.
fn perf_records(directory: &Path, progress: &Scope<'_>) -> io::Result<(Vec<Value>, Dict)> {
    let path = directory.join("perf-status.json");

    let sources = if path.exists() {
        read_json(&path)?
    } else {
        obj! {}
    };
    let mut coverage = Dict::new();
    coverage.insert(
        "kernel_stacks",
        obj! { "status" => "unavailable", "reason" => "user-space capture" },
    );
    let mut records = Vec::new();

    for (source, _) in EVENTS {
        let status = match sources["sources"]
            .as_dict()
            .and_then(|dict| dict.get(source))
        {
            Some(status) => status.clone(),
            None => obj! { "status" => "unavailable", "reason" => "perf capture metadata absent" },
        };
        let progress = progress.source(source);
        let (rows, mut status) = perf::decode(directory, source, status, &progress);
        progress.run(Stage::PerfSelect, || {
            let mut excluded = 0;

            for sample in &rows {
                let (pid, tid) = (sample.pid.to_string(), sample.tid.to_string());
                let before = &sources["before"][pid.as_str()];
                let after = &sources["after"][pid.as_str()];
                let started = &before["start"];
                let thread_started = &before["threads"][tid.as_str()];
                let end_ns = sample.timestamp_ns;

                let duration = if source == "off_cpu" {
                    sample.period_ns
                } else {
                    0
                };
                let start_ns = end_ns - duration;
                let within = status["start_ns"]
                    .as_i128()
                    .is_some_and(|lower| start_ns >= lower)
                    && status["end_ns"]
                        .as_i128()
                        .is_some_and(|upper| end_ns < upper);

                if started.is_null()
                    || key_of(started) != key_of(&after["start"])
                    || thread_started.is_null()
                    || key_of(thread_started) != key_of(&after["threads"][tid.as_str()])
                    || end_ns >= SYNTHETIC_OFFCPU_TIME
                    || duration < 0
                    || !within
                {
                    excluded += 1;
                    continue;
                }

                records.push(record(sample, source, started, thread_started, before));
            }

            // perf-ok: per-item string, count bounded by the input list
            let kind = format!("stack-{source}");
            let selection: Vec<&[Value]> = records
                .iter()
                .filter(|row| row["kind"].s() == kind)
                .map(|row| row["args"]["frames"].items())
                .collect();
            let resolved = selection
                .iter()
                .filter(|frames| {
                    frames
                        .last()
                        .is_some_and(|leaf| leaf["function"].s() != "[unknown]")
                })
                .count();
            let inline = selection
                .iter()
                .filter(|frames| frames.iter().any(|frame| frame["inline"].truthy()))
                .count();
            status.set("samples", rows.len());
            status.set("excluded_samples", excluded);
            status.set(
                "samples_with_callers",
                selection.iter().filter(|frames| frames.len() > 1).count(),
            );
            status.set("samples_with_resolved_leaf", resolved);
            status.set("samples_with_inline", inline);
            coverage.insert(source, status);
        });
    }

    Ok((records, coverage))
}

/// Python `analyze(directory, capture_id, boot_id, records, rejected)`.
fn write(
    directory: &Path,
    capture_id: &Value,
    boot_id: &Value,
    records: &[Value],
    rejected: Dict,
    progress: &Scope<'_>,
) -> io::Result<()> {
    let _analysis = diagnostics::stage(DiagnosticStage::StackAnalysis);
    let (samples, mut coverage) = progress.run(Stage::PerfRecords, || {
        diagnostics::during(DiagnosticStage::StackDecode, || {
            perf_records(directory, progress)
        })
    })?;

    if !rejected.is_empty() {
        let row = obj! {
            "status" => "partial",
            "reason" => "incompatible evidence excluded",
            "rejected" => rejected,
        };

        coverage.insert("sidecars", row);
    }

    let (windows, causes) = progress.run(Stage::Graphs, || {
        diagnostics::during(DiagnosticStage::StackGraphs, || graphs(&samples, records))
    });
    let submit_sites: Vec<Value> = records
        .iter()
        .filter(|row| {
            row["kind"].s() == "gpu-job-submit"
                && !row["submit_id"].is_null()
                && row["args"]["submit_site"].truthy()
        })
        .map(|row| {
            let mut site = Dict::new();

            for field in WINDOW_FIELDS.iter().filter(|field| row.has(field)) {
                site.insert(*field, row[*field].clone());
            }

            site.insert("function", row["args"]["submit_site"].clone());
            Value::Dict(site)
        })
        .collect();
    let heap = progress.run(Stage::Heap, || retained(records));
    let observed = heap["observed_lifetimes"].truthy() || heap["invalid_lifetimes"].truthy();
    let status = if observed { "partial" } else { "unavailable" };
    coverage.insert(
        "heap",
        obj! { "status" => status, "reason" => "observed allocation lifetimes" },
    );
    let summary = obj! {
        "windows" => windows,
        "causes" => causes,
        "cpu_spans" => progress.run(Stage::Spans, || {
            diagnostics::during(DiagnosticStage::StackCpuSpans, || exclusive_spans(&samples, records))
        }),
        "submit_sites" => submit_sites,
        "heap" => heap,
        "heaptrack" => obj! {},
    };

    let _publish = diagnostics::stage(DiagnosticStage::StackPublish);
    let document = obj! {
        "schema_version" => SCHEMA_VERSION,
        "clock_domain" => CLOCK_DOMAIN,
        "source" => "stacks",
        "capture_id" => capture_id,
        "boot_id" => boot_id,
        "coverage" => coverage,
        "records" => samples,
        "summary" => summary,
    };

    let contents = progress.run(Stage::Serialize, || dumps(&document, Style::Spaced));
    progress.run(Stage::Publish, || {
        atomic(directory, "stacks.evidence.json", contents.as_bytes())
    })?;
    drop(contents);
    progress.run(Stage::Markdown, || {
        atomic(directory, "stacks.md", lines::render(&document).as_bytes())
    })
}

/// Python `capture_stacks`: writes `stacks.evidence.json` and `stacks.md`.
pub fn analyze(
    directory: &Path,
    events: &Analyzer,
    capture: &Value,
    session: &Value,
    coverage: &Value,
    frames: &[Value],
) -> io::Result<()> {
    let _ = (session, coverage);
    let progress = Progress::new(directory, &capture["capture_id"]);
    let progress = progress.scope();
    progress.run(Stage::Stacks, || {
        let prepare = diagnostics::stage(DiagnosticStage::StackPrepare);
        let perf_status = directory.join("perf-status.json");

        let status = if perf_status.exists() {
            read_json(&perf_status)?
        } else {
            obj! {}
        };
        let directory_name = directory
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let capture_id = if capture.has("capture_id") {
            capture["capture_id"].clone()
        } else {
            directory_name.into()
        };

        let boot_id = if capture.has("boot_id") {
            capture["boot_id"].clone()
        } else {
            status["boot_id"].clone()
        };

        if !capture_id.truthy() || !boot_id.truthy() {
            return Ok(());
        }

        let (mut records, rejected) = windows::sidecars(directory, &capture_id, &boot_id)?;
        let owner = windows::owner(capture, &status);
        let observed: HashSet<&str> = records.iter().map(|row| row["kind"].s()).collect();
        let mut added = Vec::new();

        if !observed.contains("stack-frame-window") {
            added.extend(windows::frame_windows(&owner, frames));
        }

        if !observed.contains("stack-input-window") {
            added.extend(windows::input_windows(&owner, events, frames));
        }

        records.extend(added);
        drop(prepare);
        write(
            directory,
            &capture_id,
            &boot_id,
            &records,
            rejected,
            &progress,
        )
    })
}
