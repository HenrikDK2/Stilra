#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::evidence::testing::{directory, document, write};
use crate::list;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;

#[test]
fn sidecar_reader_silently_rejects_filesystem_parse_and_schema_errors() {
    let area = directory();
    let path = area.path().join("sidecar.json");
    let (capture, boot) = (Value::from("capture"), Value::from("boot"));
    assert!(read_sidecar(&path, &capture, &boot).is_none());
    assert!(read_sidecar(area.path(), &capture, &boot).is_none());
    fs::write(&path, b"{").unwrap();
    assert!(read_sidecar(&path, &capture, &boot).is_none());
    write(&path, &Value::Null);
    assert!(read_sidecar(&path, &capture, &boot).is_none());
    for version in [Value::Float(1.0), Value::Bool(true), Value::Int(2)] {
        let mut document = document();
        document.set("schema_version", version);
        write(&path, &document);
        assert!(read_sidecar(&path, &capture, &boot).is_none());
    }
    let document = document();
    write(&path, &document);
    assert_eq!(read_sidecar(&path, &capture, &boot), Some(document));
}

#[test]
fn sidecar_reader_keeps_numeric_identity_equality_without_boolean_aliasing() {
    let area = directory();
    let path = area.path().join("sidecar.json");
    for field in ["capture_id", "boot_id"] {
        for (actual, expected, accepted) in [
            (Value::Float(1.0), Value::Int(1), true),
            (Value::Int(1), Value::Float(1.0), true),
            (
                Value::Big(1 << 80),
                Value::Float((1_u128 << 80) as f64),
                true,
            ),
            (Value::Float(1.5), Value::Int(1), false),
            (Value::Bool(true), Value::Int(1), false),
            (Value::Int(1), Value::Bool(true), false),
            (Value::Int(0), Value::Int(0), false),
            (Value::from(""), Value::from(""), false),
            (Value::Null, Value::Null, false),
        ] {
            let mut document = document();
            document.set(field, actual.clone());
            let mut wanted = document.clone();
            wanted.set(field, expected.clone());
            write(&path, &document);
            assert_eq!(
                read_sidecar(&path, &wanted["capture_id"], &wanted["boot_id"]).is_some(),
                accepted,
                "{field}: {actual:?} against {expected:?}",
            );
        }
    }
}

#[test]
fn service_discovery_keeps_numeric_suffix_and_exit_requirements() {
    let area = directory();
    let mut tail = document();
    tail.set("exit_ns", 100);
    tail.set(
        "records",
        list![obj! {
            "kind" => "service:work", "pid" => 7, "process_start_ticks" => 9,
            "timestamp_ns" => 10, "args" => obj! {},
        }],
    );
    for name in [
        "worker-7.evidence.json",
        "worker.evidence.json",
        ".hidden-9.evidence.json",
    ] {
        write(&area.path().join(name), &tail);
    }
    write(
        &area
            .path()
            .join(OsString::from_vec(b"\xff-12.evidence.json".to_vec())),
        &tail,
    );
    tail.set("exit_ns", Value::Null);
    write(&area.path().join("worker-8.evidence.json"), &tail);
    tail.set("exit_ns", 100);
    tail.set("boot_id", "other-boot");
    write(&area.path().join("worker-11.evidence.json"), &tail);
    fs::write(area.path().join("broken-10.evidence.json"), b"{").unwrap();
    write_service_evidence(
        area.path(),
        &Analyzer::default(),
        &document(),
        &Value::Null,
        &obj! {},
        &[],
    )
    .unwrap();
    let output =
        json::parse(&fs::read(area.path().join("services.evidence.json")).unwrap()).unwrap();
    assert_eq!(output["records"].items().len(), 1);
    assert_eq!(
        output["records"].items()[0]["kind"],
        Value::from("service:work")
    );
    assert_eq!(
        output["records"].items()[0]["args"]["component"],
        Value::from("fixture")
    );
}

#[test]
fn service_events_survive_removing_trace_after_merge() {
    let area = directory();
    let root = area.path();
    let file = root.join("worker-7.trace.json");
    fs::write(&file,r#"{"processId":7,"processStartTicks":1,"traceEvents":[{"pid":7,"tid":2,"name":"service:work","ts":1,"args":{}}]}"#).unwrap();
    let mut target = fs::File::create(root.join("trace.json")).unwrap();
    let inputs = crate::trace::Inputs {
        samples: &[],
        ticks: &Value::Null,
        capture: &Value::Null,
        analyzer_kinds: &Default::default(),
    };
    let merged = crate::trace::merge(root, &mut target, &inputs, None).unwrap();
    fs::remove_file(file).unwrap();
    write_service_evidence(
        root,
        &merged.events.analyzer,
        &document(),
        &Value::Null,
        &obj! {},
        &[],
    )
    .unwrap();
    let output = crate::files::read_json(&root.join("services.evidence.json")).unwrap();
    assert_eq!(output["records"][0]["args"]["component"].s(), "worker");
}
