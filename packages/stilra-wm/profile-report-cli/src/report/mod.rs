//! Rebuild the merged trace and compact owner report from raw artifacts (`report.md`,
//! `report.json`, `trace.json`, `collector.evidence.json` and the analyzer sidecars).

mod build;
mod markdown;
mod publication;

use crate::events::Analyzer;
use crate::json::{self, Dict, Style, Value};
use crate::session_segments::{self, Recording};
use crate::{attribution, evidence, gpu_clients, obj, services, stacks, trace};
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use crate::files::{atomic, jsonl, pretty, read_json};
use build::{Parts, build};
pub use markdown::markdown;

/// One registered analyzer: required compositor event kinds and the callback
/// `(directory, analyzer events, capture, session, coverage, frames)`.
pub type AnalyzerFn = fn(&Path, &Analyzer, &Value, &Value, &Value, &[Value]) -> io::Result<()>;

fn analyzers() -> [(&'static [&'static str], AnalyzerFn); 4] {
    [
        (gpu_clients::KINDS, gpu_clients::analyze),
        (stacks::KINDS, stacks::analyze),
        (
            attribution::FRAME_KINDS,
            attribution::collect_frame_evidence,
        ),
        (&[], services::write_service_evidence),
    ]
}

fn whole_session(capture: &mut Value, recording: &Recording) -> bool {
    let captured = capture["start_mono_ns"].i() + capture["duration_ns"].i();
    let (Some(first), Some(end)) = (recording.first_ns(), recording.end_ns(captured)) else {
        return false;
    };

    // `profile-dump` saves from cutoff 0: the capture is the whole session, not "since boot".
    capture.set("start_mono_ns", first);
    capture.set("duration_ns", end - first);

    true
}

/// Write the exit evidence of the processes in `producers` that `runtime` saw exit.
fn exit_evidence(
    directory: &Path,
    runtime: &Path,
    capture: &Value,
    producers: &Dict,
) -> io::Result<()> {
    let live: HashSet<(i64, i64)> = producers
        .values()
        .map(|row| (row["pid"].i(), row["process_start_ticks"].i()))
        .collect();

    for (name, tail) in evidence::exit_evidence(runtime, capture, &live) {
        let mut text = json::dumps(&tail, Style::Spaced);
        text.push('\n');
        atomic(directory, &name, text.as_bytes())?;
    }

    Ok(())
}

/// Write `trace.json`, the merged trace of the capture.
fn write_trace(
    directory: &Path,
    inputs: &trace::Inputs<'_>,
    recording: Option<&mut Recording>,
) -> io::Result<trace::Merged> {
    let mut merged = None;
    stilra_os_api::AtomicWrite::private(directory.join("trace.json"))
        .without_sync()
        .write_with(|file| {
            merged = Some(trace::merge(directory, file, inputs, recording)?);
            Ok(())
        })?;

    Ok(merged.expect("write_with succeeds only after its closure"))
}

/// Create viewable artifacts from an existing recording (a directory or a profile zip); return
/// the report data. `runtime` is set when called at the end of a live capture.
pub fn report(directory: &Path, runtime: Option<&Path>) -> io::Result<Value> {
    let _stall = stilra_log::StallGuard::start("profile", "report", 10_000);
    let directory: PathBuf = if directory.is_file() {
        session_segments::unpack(directory)?
    } else {
        directory.to_path_buf()
    };
    publication::rebuild(&directory, || assemble(&directory, runtime))
}
fn assemble(directory: &Path, runtime: Option<&Path>) -> io::Result<Value> {
    let samples = jsonl(&directory.join("samples.jsonl"))?;
    let mut frames = jsonl(&directory.join("frames.jsonl"))?;
    let mut capture = read_json(&directory.join("capture.json"))?;
    let mut recording = Some(Recording::new(directory)).filter(Recording::is_some);

    // A timed capture's segments start with it. A dump holds the session so far.
    if capture["mode"].s() == "rolling"
        && let Some(found) = &recording
        && !whole_session(&mut capture, found)
    {
        recording = None;
    }

    let session_file = directory.join("session.json");

    let session = if session_file.exists() {
        read_json(&session_file)?
    } else {
        obj! {}
    };
    let ticks = capture["clock_ticks"].clone();
    let kinds: HashSet<&str> = analyzers()
        .iter()
        .flat_map(|(names, _)| names.iter().copied())
        .collect();
    let inputs = trace::Inputs {
        samples: &samples,
        ticks: &ticks,
        capture: &capture,
        analyzer_kinds: &kinds,
    };

    let merged = write_trace(directory, &inputs, recording.as_mut())?;
    let producer = merged
        .producers
        .get("wm.trace.json")
        .cloned()
        .unwrap_or_default();
    capture.set(
        "process_start_ticks",
        producer["process_start_ticks"].clone(),
    );
    let mut sources = evidence::coverage(
        &capture,
        &merged.producers,
        &merged.dropped,
        &merged.overwritten,
        &samples,
        directory,
    );
    let mut span = Value::Null;

    if let Some(recording) = &recording {
        // Frame rows come from the dump's snapshot (newest samples): say so rather than imply
        // they cover the whole session.
        let newest = frames.iter().map(|frame| frame["frame_ns"].i()).min();
        let end = capture["start_mono_ns"].i() + capture["duration_ns"].i();
        span = recording.summary(newest, end);
        let events_from = recording.events_from_ns();

        if events_from > capture["start_mono_ns"].i() {
            capture.set("events_from_ns", events_from);
        }

        if sources["frames"]["status"].s() == "complete" && recording.beyond_trace() {
            let mut partial = sources["frames"].clone();
            partial.set("status", "partial");
            partial.set(
                "reason",
                "frames.jsonl covers only the newest part of the recording",
            );
            sources.set("frames", partial);
        }
    }

    if runtime.is_some() {
        atomic(directory, "capture.json", &pretty(&capture))?;
    }

    if let (Some(runtime), true) = (runtime, capture["boot_id"].truthy()) {
        exit_evidence(directory, runtime, &capture, &merged.producers)?;
    }

    if sources["frames"]["status"].s() == "unavailable" {
        frames.clear();
    }

    build(
        directory,
        &samples,
        &mut frames,
        Parts {
            capture,
            session,
            sources,
            span,
            merged,
        },
    )
}

#[cfg(test)]
mod tests;
