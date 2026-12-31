#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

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
    let [row] = &report.inputs[..] else {
        panic!("one input response expected");
    };
    let gap = |start: &str, end: &str| row[end].i() - row[start].i();
    assert_eq!(row["status"].s(), "composited");
    assert_eq!(gap("input_ns", "dispatch_ns"), 1000);
    assert_eq!(gap("delivery_ns", "commit_ns"), 2000);
    assert_eq!(gap("commit_ns", "ready_ns"), 1000);
    assert!(row["presented_ns"].is_null());
}

#[test]
fn missing_event_array_is_not_empty() {
    let stage =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".trace-array-")
            .unwrap();
    let path = stage.path().join("wm.trace.json");
    let mut target = std::fs::File::create(stage.path().join("target")).unwrap();
    let inputs = super::Inputs {
        samples: &[],
        ticks: &crate::json::Value::Null,
        capture: &crate::json::Value::Null,
        analyzer_kinds: &HashSet::new(),
    };
    for (body, valid) in [
        ("{}", false),
        (r#"{"traceEvents":false}"#, false),
        (r#"{"traceEvents":[]}"#, true),
    ] {
        std::fs::write(&path, body).unwrap();
        assert_eq!(
            super::merge(stage.path(), &mut target, &inputs, None).is_ok(),
            valid
        );
    }
}

#[test]
fn coincident_dispatches_are_not_overwritten() {
    let mut events = crate::events::Events::default();
    for name in ["key-dispatch", "pointer-button-dispatch"] {
        events.push(
            name,
            obj! {"name"=>name,"ts"=>5,"args"=>obj!{"arg1"=>4,"arg2"=>1}}.into(),
        );
    }

    let result = crate::attribution::links::analyze_frames(&events, &[], None);
    assert_eq!(result.inputs.len(), 2);
    assert!(
        result
            .inputs
            .iter()
            .all(|row| row["status"].s() == "unknown")
    );
}
