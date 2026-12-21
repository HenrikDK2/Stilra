use super::decode::{NO_DURATION, Record, encode};
use super::*;
use crate::json::{Style, dumps};
use std::fs;
use stilra_os::file_tree::Stage;

fn scratch(tag: &str) -> Stage {
    Stage::with_prefix(
        &std::env::temp_dir(),
        &format!(".stilra-profile-segments-{tag}-"),
    )
    .unwrap()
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
    let stage = scratch("recording");
    let root = stage.path();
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
    let held = encode(&["frame"], &[sample(0, 5_000_000, 2_500, 0)]);
    fs::write(segments.join("seg-00000003.seg"), held).unwrap();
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

    let mut recording = Recording::new(root);
    assert!(recording.is_some());
    assert_eq!(
        (recording.first_ns(), recording.last_ns()),
        (Some(1000), Some(6_000_000))
    );
    recording.count_trace(&[
        crate::obj! { "name" => "frame", "ph" => "X", "tid" => 9, "ts" => 5000.0, "dur" => 2.5 },
        crate::obj! { "name" => "?", "ph" => "i", "tid" => 9, "ts" => 9000.0 },
        crate::obj! { "name" => "x", "ph" => "M" },
    ]);
    let events: Vec<String> = recording
        .events(42)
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
    let summary = recording.summary(Some(1500), 7_000_000);
    assert_eq!(
        summary["line"].s(),
        "Session span 0.0 s (monotonic 1000 to 7000000 ns) · 1 of 3 segments read, \
         1 already in the compositor trace (1 unreadable) · PRUNED 2 oldest segments \
         (3.0 MiB): nothing before monotonic 500 ns is recorded \
         · frame sections cover only the newest 0.0 s"
    );
    assert_eq!(
        summary["lines"][0].s(),
        "  - frame: 2 events (285.8/s), 0.0 ms busy (0.04% of the span)"
    );
}

/// Five segments of one sample each, one per microsecond. The trace holds the fourth and a
/// second thread's event from before all of them; the fifth was written after the dump.
#[test]
fn segments_past_the_budget_leave_a_known_start() {
    let stage = scratch("budget");
    let root = stage.path();
    let segments = root.join(DIRECTORY);
    fs::create_dir_all(&segments).unwrap();
    let mut index = Vec::new();

    for number in 1..=5 {
        let stamp = number * 1_000;
        let name = format!("seg-{number:08}.seg");
        let bytes = encode(&["frame"], &[sample(0, stamp, 100, 0)]);
        fs::write(segments.join(&name), bytes).unwrap();
        index.push(crate::obj! {
            "file" => name,
            "first_ns" => stamp as i64,
            "last_ns" => stamp as i64,
            "samples" => 1,
        });
    }

    fs::write(
        segments.join("index.json"),
        dumps(&Value::List(index), Style::Compact),
    )
    .unwrap();
    let trace = [
        crate::obj! { "name" => "start", "ph" => "i", "tid" => 3, "ts" => 0.5 },
        crate::obj! { "name" => "frame", "ph" => "X", "tid" => 9, "ts" => 4.0, "dur" => 0.1 },
    ];
    let scanned = |budget| {
        let mut recording = Recording::new(root);
        recording.budget = budget;
        recording.count_trace(&trace);
        let stamps: Vec<f64> = recording.events(42).map(|item| item["ts"].f()).collect();
        (stamps, recording.events_from_ns(), recording.covered)
    };

    assert_eq!(scanned(9), (vec![1.0, 2.0, 3.0], 0, 2));
    assert_eq!(scanned(4), (vec![2.0, 3.0], 1_000, 2));

    // The trace replayed the newest segment itself, so only older unreadable ones are lost.
    for number in 1..=5 {
        fs::write(segments.join(format!("seg-{number:08}.seg")), b"").unwrap();
    }
    assert_eq!(scanned(1), (vec![], 3_000, 0));
}

#[test]
fn unpack_stored_zip() {
    let stage = scratch("zip");
    let root = stage.path();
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
}

#[test]
fn unpack_deflated_capture_checks_stream_lengths_and_crc() {
    let stage = scratch("deflate");
    let root = stage.path();
    let archive = root.join("profile.zip");
    let name = "recording/capture.json";
    // Independent zlib raw DEFLATE of "{}".
    let data = b"\xab\xae\x05\x00";
    let crc = 0xa3a6_bf43;
    let write = |payload: &[u8], size: u32, checksum: u32| {
        zip::write_stored(&archive, &[(name, payload)]);
        let mut bytes = fs::read(&archive).unwrap();
        let central = 30 + name.len() + payload.len();
        for method in [8, central + 10] {
            bytes[method] = 8;
            bytes[method + 6..method + 10].copy_from_slice(&checksum.to_le_bytes());
            bytes[method + 14..method + 18].copy_from_slice(&size.to_le_bytes());
        }
        fs::write(&archive, bytes).unwrap();
    };
    write(data, 2, crc);
    let directory = unpack(&archive).unwrap();
    assert_eq!(fs::read(directory.join("capture.json")).unwrap(), b"{}");

    for (payload, size, checksum) in [
        (&data[..3], 2, crc),
        (&b"\xab\xae\x05\x00!"[..], 2, crc),
        (data, 1, crc),
        (data, 3, crc),
        (data, 2, 0),
    ] {
        write(payload, size, checksum);
        assert!(unpack(&archive).is_err());
        assert!(!root.join("profile-2").exists());
    }
    write(data, 2, crc);
    let valid = fs::read(&archive).unwrap();
    let central = 30 + name.len() + data.len();
    for index in [8, central + 34, valid.len() - 2] {
        let mut malformed = valid.clone();
        malformed[index] ^= 1;
        fs::write(&archive, malformed).unwrap();
        assert!(unpack(&archive).is_err());
        assert!(!root.join("profile-2").exists());
    }
}

#[test]
fn unpack_preserves_existing_directory_and_returns_confined_capture() {
    let stage = scratch("safe-zip");
    let root = stage.path();
    let archive = root.join("profile.zip");
    fs::create_dir(root.join("profile")).unwrap();
    let existing = root.join("profile/existing");
    fs::write(&existing, b"keep").unwrap();
    zip::write_stored(&archive, &[("../recording/capture.json", b"{}")]);
    let directory = unpack(&archive).unwrap();
    assert_eq!(directory, root.join("profile-2/recording"));
    assert_eq!(fs::read(directory.join("capture.json")).unwrap(), b"{}");
    assert_eq!(fs::read(existing).unwrap(), b"keep");
}
