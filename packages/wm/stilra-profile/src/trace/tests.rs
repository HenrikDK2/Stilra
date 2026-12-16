use super::{Export, Merged};
use crate::obj;
use std::collections::HashSet;

#[test]
fn distinguishes_draws_from_visits_and_preserves_legacy_unknowns() {
    let kinds = HashSet::new();
    let exporter = Export {
        name: "wm.trace.json".into(),
        analyzer_kinds: &kinds,
    };
    let mut merged = Merged::default();
    for (pixels, flags, shader) in [(0, 0, 0), (0, 0, 1), (64, 3, 2), (64, 1, 2)] {
        exporter.bucket(
            &mut merged,
            obj! {
                "name" => "surface-scene", "ph" => "X", "dur" => 1,
                "args" => obj! {"arg0" => 1, "arg1" => pixels, "arg2" => flags, "arg3" => shader}
            },
        );
    }
    let report = merged.work.summary();
    let rows = report["scene"].items();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.iter().map(|r| r["total"].i()).sum::<i64>(), 128);
    assert!(rows.iter().any(|r| r["path"].s() == "BLIT declared opaque"));
    assert!(rows.iter().any(|r| r["path"].s() == "BLIT unknown alpha"));
    assert!(report["capture"].is_null());
}

#[test]
fn joins_pointer_dispatch_only_to_a_subsequent_same_surface_commit() {
    let kinds = HashSet::new();
    let exporter = Export {
        name: "wm.trace.json".into(),
        analyzer_kinds: &kinds,
    };
    let mut merged = Merged::default();
    for (name, time, [first, second, fourth]) in [
        ("pointer-dispatch", 2, [0, 1, 1000]),
        ("pointer-delivery-surface", 3, [9, 0, 2000]),
        ("client-commit", 4, [7, 0, 0]),
        ("client-commit", 5, [9, 0, 0]),
        ("buffer-ready", 6, [9, 5000, 0]),
    ] {
        exporter.bucket(
            &mut merged,
            obj! {
                "name" => name, "ts" => time, "args" => obj! {
                    "arg0" => first, "arg1" => second, "arg2" => 0, "arg3" => fourth
                }
            },
        );
    }
    let frames = [obj! {
        "frame" => 1,
        "composited_ns" => 8000,
        "surfaces" => vec![obj! {
            "surface_id" => 9,
            "commit_received_ns" => 5000,
            "commit_applied_ns" => 7000
        }]
    }];
    let report = crate::attribution::links::analyze_frames(&merged.events, &frames, None);
    let (status_counts, stages) = crate::attribution::links::input_statistics(&report.inputs);
    assert_eq!(status_counts["composited"].i(), 1);
    let stages = &stages;
    assert_eq!(stages["input_to_dispatch_ns"]["max"].i(), 1000);
    assert_eq!(stages["delivery_to_commit_ns"]["max"].i(), 2000);
    assert_eq!(stages["commit_to_ready_ns"]["max"].i(), 1000);
    assert!(stages["input_to_present_ns"]["max"].is_null());
}
