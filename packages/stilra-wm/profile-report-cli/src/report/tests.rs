//! Reports of whole captures: what they claim about time the compositor trace leaves out.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::report;
use crate::evidence::{CLOCK_DOMAIN, SCHEMA_VERSION};
use crate::json::{Style, Value, dumps};
use crate::obj;
use crate::session_segments::{NO_DURATION, TestRecord as Record, encode, test_event as event};
use std::fs;
use std::path::Path;
use stilra_os_files::file_tree::Stage;

const SECOND: u64 = 1_000_000_000;
const START: u64 = 1_000 * SECOND;
const FRAME: u64 = SECOND / 60;
const SECONDS: u64 = 20;
/// The trace and the frame rows hold the loop thread from here on.
const TRACE_FROM: u64 = START + 600 * FRAME;
const LOOP: u32 = 1;
const QUIET: u32 = 2;

fn commits(from: u64, to: u64) -> impl Iterator<Item = Record> {
    (0..)
        .map(move |frame| from + frame * FRAME)
        .take_while(move |stamp| *stamp < to)
        .map(|stamp| Record {
            name: 0,
            stamp,
            duration: 100_000,
            args: [7, 0, 0, 0],
            thread: LOOP,
            counter: 0,
        })
}

fn lines(rows: impl Iterator<Item = Value>) -> String {
    rows.map(|row| dumps(&row, Style::Compact) + "\n").collect()
}

/// A window drawing at 60 Hz for the whole capture. The loop thread's first half is only in the
/// segments, while a thread that recorded one event at the start still had it in memory.
/// Without `drawn_before`, the window drew nothing in that half and no segment is left out.
fn write_capture(root: &Path, mode: &str, drawn_before: bool) {
    let segments = root.join("session-segments");
    fs::create_dir_all(&segments).unwrap();
    let segment = if drawn_before {
        START + FRAME..TRACE_FROM
    } else {
        TRACE_FROM..START + SECONDS * SECOND
    };
    let older: Vec<Record> = commits(segment.start, segment.end).collect();
    fs::write(
        segments.join("seg-00000001.seg"),
        encode(&["client-commit"], &older),
    )
    .unwrap();
    let row = obj! {
        "file" => "seg-00000001.seg",
        "first_ns" => older[0].stamp as i64,
        "last_ns" => older.last().unwrap().stamp as i64,
        "samples" => older.len() as i64,
    };
    fs::write(
        segments.join("index.json"),
        dumps(&Value::List(vec![row]), Style::Compact),
    )
    .unwrap();

    let quiet = Record {
        name: 1,
        stamp: START,
        duration: NO_DURATION,
        args: [0; 4],
        thread: QUIET,
        counter: 0,
    };
    let events: Vec<Value> = std::iter::once(quiet)
        .chain(commits(TRACE_FROM, START + SECONDS * SECOND))
        .map(|record| {
            let name = ["client-commit", "worker-started"][record.name as usize];
            event(name, &record, 42)
        })
        .collect();
    let trace = obj! {
        "traceEvents" => events,
        "processId" => 42,
        "droppedEvents" => 0,
        "overwrittenEvents" => 0,
        "profile" => obj! {
            "boot_id" => "boot",
            "clock_domain" => CLOCK_DOMAIN,
            "schema_version" => SCHEMA_VERSION,
            "start_ns" => START as i64,
            "end_ns" => (START + SECONDS * SECOND) as i64,
            "lane_exhausted" => 0,
        },
    };
    fs::write(root.join("wm.trace.json"), dumps(&trace, Style::Compact)).unwrap();

    let frames = commits(TRACE_FROM, START + SECONDS * SECOND).map(|record| {
        let stamp = record.stamp as i64;
        obj! { "frame_ns" => stamp, "presented_ns" => stamp }
    });
    fs::write(root.join("frames.jsonl"), lines(frames)).unwrap();
    let samples = (0..=SECONDS as i64).map(|second| {
        let process = obj! {
            "pid" => 42,
            "started" => 1,
            "name" => "wm",
            "voluntary" => second * 700,
        };
        obj! {
            "mono_ns" => (START + second as u64 * SECOND) as i64,
            "processes" => Value::List(vec![process]),
        }
    });
    fs::write(root.join("samples.jsonl"), lines(samples)).unwrap();
    let capture = obj! {
        "mode" => mode,
        "boot_id" => "boot",
        "clock_domain" => CLOCK_DOMAIN,
        "schema_version" => SCHEMA_VERSION,
        "start_mono_ns" => START as i64,
        "duration_ns" => (SECONDS * SECOND) as i64,
        "clock_ticks" => 100,
        "wm_pid" => 42,
    };
    fs::write(root.join("capture.json"), dumps(&capture, Style::Compact)).unwrap();
}

/// Episode labels, how many idle periods the frames show, and the processes awake in them.
fn claims(data: &Value) -> (Vec<&str>, usize, usize) {
    let episodes = data["diagnosis"]["episodes"].items();

    (
        episodes.iter().map(|row| row["label"].s()).collect(),
        data["idle"]["periods"].items().len(),
        data["idle"]["sources"].items().len(),
    )
}

fn stage() -> Stage {
    Stage::with_prefix(&std::env::temp_dir(), ".stilra-profile-report-").unwrap()
}

#[test]
fn time_the_trace_leaves_out_is_not_idle() {
    let reports = ["rolling", "timed"].map(|mode| {
        let stage = stage();
        write_capture(stage.path(), mode, true);
        report(stage.path(), None).unwrap()
    });
    let busy = (vec!["video/game cadence"], 0, 0);

    assert_eq!(
        reports.each_ref().map(claims),
        [busy.clone(), busy],
        "rolling, timed"
    );
}

#[test]
fn a_quiet_start_the_trace_covers_stays_idle() {
    let stage = stage();
    write_capture(stage.path(), "timed", false);
    let data = report(stage.path(), None).unwrap();

    // The first drawn half second holds one frame.
    let labels = vec!["idle", "client activity", "video/game cadence"];
    assert_eq!(claims(&data), (labels, 1, 1));
}

#[test]
fn lost_events_leave_unknown_time() {
    let stage = stage();
    let root = stage.path();
    write_capture(root, "timed", true);
    let pruned = obj! {
        "pruned_segments" => 1,
        "pruned_bytes" => 1,
        "pruned_before_ns" => (START + 5 * SECOND) as i64,
    };
    fs::write(
        root.join("session.recording.json"),
        dumps(&pruned, Style::Compact),
    )
    .unwrap();
    let data = report(root, None).unwrap();

    assert_eq!(
        claims(&data),
        (vec!["events not analysed", "video/game cadence"], 0, 0)
    );
    let missing = dumps(&data["diagnosis"]["missing_evidence"], Style::Compact);
    assert!(
        missing.contains("compositor events of the first 5.0 s"),
        "{missing}"
    );
}

#[test]
fn failed_rebuild_restores_previous_products() {
    let stage = stage();
    let root = stage.path();
    write_capture(root, "timed", false);
    fs::write(root.join("trace.json"), b"original").unwrap();
    fs::write(root.join("report.json"), b"proven").unwrap();
    fs::write(root.join("perf-status.json"), b"{").unwrap();
    assert!(report(root, None).is_err());
    assert_eq!(fs::read(root.join("trace.json")).unwrap(), b"original");
    assert_eq!(fs::read(root.join("report.json")).unwrap(), b"proven");
    assert!(!root.join("memory-diagnostics.json").exists());
}
