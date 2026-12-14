//! Rebuild the merged trace and compact owner report from raw artifacts (`report.md`,
//! `report.json`, `trace.json`, `collector.evidence.json` and the analyzer sidecars).

mod build;
pub mod lines;
mod markdown;
pub(crate) mod progress;

use crate::events::Analyzer;
use crate::json::{self, Dict, Style, Value};
use crate::session_segments::{self, Recording};
use crate::{attribution, evidence, gpu_clients, obj, services, stacks, trace};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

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

/// Python `[json.loads(line) for line in path.open() if line.strip()]`.
pub fn jsonl(path: &Path) -> io::Result<Vec<Value>> {
    Ok(json::parse_lines(
        &fs::read(path).map_err(|error| crate::host::os_error(error, path))?,
    )?)
}

/// Read and parse one JSON file.
pub fn read_json(path: &Path) -> io::Result<Value> {
    Ok(json::parse(
        &fs::read(path).map_err(|error| crate::host::os_error(error, path))?,
    )?)
}

/// Write `name` in `directory` through a unique temporary file and a rename (report reruns can
/// overlap).
pub fn atomic(directory: &Path, name: &str, contents: &[u8]) -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
    let temporary = directory.join(format!(".tmp{}-{serial}", std::process::id()));
    let result =
        fs::write(&temporary, contents).and_then(|()| fs::rename(&temporary, directory.join(name)));

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }

    result
}

/// `json.dumps(value, indent=2) + "\n"`.
pub fn pretty(value: &Value) -> Vec<u8> {
    let mut text = json::dumps(value, Style::Indent);
    text.push('\n');

    text.into_bytes()
}

fn whole_session(capture: &mut Value, recording: &Recording) -> bool {
    let (Some(first), Some(last)) = (recording.first_ns(), recording.last_ns()) else {
        return false;
    };

    // `profile-dump` saves from cutoff 0: the capture is the whole session, not "since boot".
    let end = capture["start_mono_ns"].i() + capture["duration_ns"].i();
    capture.set("start_mono_ns", first);
    capture.set("duration_ns", end.max(last) - first);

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

/// Create viewable artifacts from an existing recording (a directory or a profile zip); return
/// the report data. `runtime` is set when called at the end of a live capture.
pub fn report(directory: &Path, runtime: Option<&Path>) -> io::Result<Value> {
    let directory: PathBuf = if directory.is_file() {
        session_segments::unpack(directory)?
    } else {
        directory.to_path_buf()
    };
    let directory = directory.as_path();
    let samples = jsonl(&directory.join("samples.jsonl"))?;
    let mut frames = jsonl(&directory.join("frames.jsonl"))?;
    let mut capture = read_json(&directory.join("capture.json"))?;
    let mut recording = (capture["mode"].s() == "rolling").then(|| Recording::new(directory));

    if let Some(found) = &recording
        && !(found.is_some() && whole_session(&mut capture, found))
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
    let temporary = directory.join(format!(".trace{}.tmp", std::process::id()));
    let inputs = trace::Inputs {
        samples: &samples,
        ticks: &ticks,
        capture: &capture,
        analyzer_kinds: &kinds,
    };

    let merged = trace::merge(directory, &temporary, &inputs, recording.as_mut());
    let merged = merged
        .and_then(|merged| fs::rename(&temporary, directory.join("trace.json")).map(|()| merged));

    if merged.is_err() {
        let _ = fs::remove_file(&temporary);
    }

    let merged = merged?;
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
        let first = recording.first_ns().unwrap_or(0);

        if sources["frames"]["status"].s() == "complete"
            && newest.is_none_or(|newest| newest > first)
        {
            let frames_coverage = sources.get("frames").clone();
            let mut partial = frames_coverage;
            partial.set("status", "partial");
            partial.set(
                "reason",
                "frames.jsonl covers only the newest part of the session",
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
