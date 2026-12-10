use super::decode::{NO_DURATION, Record, encode};
use super::*;
use crate::json::{Style, dumps};
use std::fs;

fn scratch(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "stilra-profile-segments-{tag}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();

    path
}

fn sample(name: u32, stamp: u64, duration: u64, counter: u8) -> Record {
    Record {
        name,
        stamp,
        duration,
        args: [1, 2, 3, 4],
        thread: 9,
        counter,
    }
}

#[test]
fn events_counts_and_summary() {
    let root = scratch("recording");
    let segments = root.join(DIRECTORY);
    fs::create_dir_all(&segments).unwrap();
    let first = encode(
        &["frame", "memory:pool"],
        &[
            sample(0, 2_000, 500, 0),
            sample(1, 1_000, NO_DURATION, 1),
            sample(5, 9_000_000, NO_DURATION, 0),
        ],
    );
    fs::write(segments.join("seg-00000001.seg"), first).unwrap();
    fs::write(segments.join("seg-00000002.seg"), b"SPS1 truncated").unwrap();
    fs::write(segments.join("seg-00000003.seg"), b"").unwrap();
    fs::write(
        segments.join("index.json"),
        r#"[{"file": "seg-00000001.seg", "first_ns": 1000, "last_ns": 2000, "samples": 3},
            {"file": "seg-00000003.seg", "first_ns": 5000000, "last_ns": 6000000, "samples": 1}]"#,
    )
    .unwrap();
    fs::write(
        root.join("session.recording.json"),
        r#"{"pruned_segments": 2, "pruned_bytes": 3145728, "pruned_before_ns": 500}"#,
    )
    .unwrap();

    let mut recording = Recording::new(&root);
    assert!(recording.is_some());
    assert_eq!(
        (recording.first_ns(), recording.last_ns()),
        (Some(1000), Some(6_000_000))
    );
    let events: Vec<String> = recording
        .events(42, 4_000_000)
        .map(|item| dumps(&item, Style::Spaced))
        .collect();
    assert_eq!(
        events,
        [
            concat!(
                r#"{"pid": 42, "tid": 9, "ts": 1.0, "name": "memory:pool", "ph": "C", "#,
                r#""args": {"value": 1, "id": 2, "width": 3, "height": 4}}"#
            ),
            concat!(
                r#"{"pid": 42, "tid": 9, "ts": 2.0, "name": "frame", "ph": "X", "dur": 0.5, "#,
                r#""args": {"arg0": 1, "arg1": 2, "arg2": 3, "arg3": 4}}"#
            ),
        ]
    );
    recording.count_trace(&[
        crate::obj! { "name" => "frame", "ph" => "X", "dur" => 2.5 },
        crate::obj! { "name" => "x", "ph" => "M" },
    ]);
    let summary = recording.summary(Some(1500), 7_000_000);
    assert_eq!(
        summary["line"].s(),
        "Session span 0.0 s (monotonic 1000 to 7000000 ns) · 1 of 3 segments read, \
         1 already in the compositor trace (1 unreadable) · PRUNED 2 oldest segments \
         (3.0 MiB): nothing before monotonic 500 ns is recorded \
         · frame sections cover only the newest 0.0 s"
    );
    assert_eq!(summary["events"][0]["name"].s(), "frame");
    assert_eq!(summary["events"][0]["count"], Value::Int(2));
    assert_eq!(
        summary["lines"][0].s(),
        "  - frame: 2 events (285.8/s), 0.0 ms busy (0.04% of the span)"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn unpack_stored_zip() {
    let root = scratch("zip");
    let archive = root.join("stilra-report-x.zip");
    zip::write_stored(
        &archive,
        &[
            ("report.txt", b"r"),
            ("profile/abc/capture.json", b"{}"),
            ("profile/abc/sub/capture.json", b"{}"),
            ("../evil", b"e"),
        ],
    );
    let directory = unpack(&archive).unwrap();
    assert_eq!(directory, root.join("stilra-report-x/profile/abc"));
    assert_eq!(fs::read(directory.join("capture.json")).unwrap(), b"{}");
    assert!(root.join("stilra-report-x/evil").is_file());
    zip::write_stored(&archive, &[("report.txt", b"r")]);
    assert_eq!(
        unpack(&archive).unwrap_err().to_string(),
        format!("{} holds no capture.json", archive.display())
    );
    let _ = fs::remove_dir_all(&root);
}
