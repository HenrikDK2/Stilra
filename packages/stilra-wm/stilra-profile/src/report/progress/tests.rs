use super::*;
use crate::json;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

struct Directory(stilra_os::file_tree::Stage);

impl Directory {
    fn new() -> Self {
        Self(
            stilra_os::file_tree::Stage::with_prefix(
                &std::env::temp_dir(),
                ".stilra-report-progress-",
            )
            .unwrap(),
        )
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn snapshot(&self) -> Value {
        let bytes = fs::read(self.path().join("report-stage.json")).unwrap();
        assert!(bytes.len() < 1024);
        json::parse(&bytes).unwrap()
    }
}

fn identity() -> Value {
    Value::from("72dfda0adaa1469781d05101b4db3c7b")
}

#[test]
fn replacement_is_readable_and_preserves_source_item_and_attempt() {
    let directory = Directory::new();
    let identity = identity();
    let progress = Progress::new(directory.path(), &identity);
    let scope = progress.scope();
    scope.run(Stage::Stacks, || {
        let first = directory.snapshot();
        assert_eq!(first["capture_id"], identity);
        assert_eq!(first["state"].s(), "running");
        assert_eq!(first["source"].s(), "none");
        assert!(first["item_index"].is_null());
        let mut previous = fs::File::open(directory.path().join("report-stage.json")).unwrap();

        scope.source("cpu").item(7).run(Stage::MappedElf, || {
            let active = directory.snapshot();
            assert_eq!(active["stage"].s(), "mapped_elf");
            assert_eq!(active["state"].s(), "running");
            assert_eq!(active["source"].s(), "cpu");
            assert_eq!(active["item_index"].i(), 7);
            assert_eq!(active["analyzer_start_ns"], first["analyzer_start_ns"]);
            assert!(active["stage_entered_ns"].i() >= first["stage_entered_ns"].i());
            assert!(active["observed_ns"].i() >= active["stage_entered_ns"].i());
        });

        let returned = directory.snapshot();
        assert_eq!(returned["state"].s(), "returned");
        assert_eq!(returned["source"].s(), "cpu");
        assert_eq!(returned["item_index"].i(), 7);
        let mut bytes = Vec::new();
        previous.read_to_end(&mut bytes).unwrap();
        assert_eq!(json::parse(&bytes).unwrap(), first);
    });

    let finished = directory.snapshot();
    assert_eq!(finished["stage"].s(), "stacks");
    assert_eq!(finished["state"].s(), "returned");
    assert_eq!(finished["source"].s(), "none");
    assert!(finished["item_index"].is_null());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);

    let another = Progress::new(directory.path(), &identity);
    another.scope().run(Stage::Stacks, || {
        assert_eq!(
            directory.snapshot()["analyzer_start_ns"],
            Value::from(another.started_ns)
        );
    });
}

#[test]
fn return_values_and_errors_are_not_diagnostic_status() {
    let directory = Directory::new();
    let identity = identity();
    let progress = Progress::new(directory.path(), &identity);
    let scope = progress.scope();
    assert_eq!(scope.run(Stage::Graphs, || 42), 42);
    let error = scope
        .run(Stage::Publish, || {
            Err::<(), _>(io::Error::new(io::ErrorKind::TimedOut, "original"))
        })
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert_eq!(error.to_string(), "original");
    assert_eq!(directory.snapshot()["state"].s(), "returned");
}

#[test]
fn unavailable_perf_sources_return_the_same_evidence() {
    let directory = Directory::new();
    let identity = identity();
    let progress = Progress::new(directory.path(), &identity);
    let status = obj! { "status" => "unavailable", "reason" => "not recorded" };
    for source in ["cpu", "off_cpu"] {
        let scope = progress.scope().source(source);
        let (rows, actual) = crate::perf::decode(directory.path(), source, status.clone(), &scope);
        assert!(rows.is_empty());
        assert_eq!(actual, status);
        let snapshot = directory.snapshot();
        assert_eq!(snapshot["stage"].s(), "perf_decode");
        assert_eq!(snapshot["state"].s(), "returned");
        assert_eq!(snapshot["source"].s(), source);
    }
}

#[test]
fn analyzer_error_and_missing_identity_returns_remain_unchanged() {
    let directory = Directory::new();
    let status = directory.path().join("perf-status.json");
    fs::write(&status, b"not-json").unwrap();
    let expected = crate::report::read_json(&status).unwrap_err().to_string();
    let capture = obj! { "capture_id" => identity(), "boot_id" => "boot" };
    let events = crate::events::Analyzer::default();
    let analyze = |capture: &Value| {
        crate::stacks::analyze(
            directory.path(),
            &events,
            capture,
            &Value::Null,
            &Value::Null,
            &[],
        )
    };
    assert_eq!(analyze(&capture).unwrap_err().to_string(), expected);
    assert_eq!(directory.snapshot()["state"].s(), "returned");
    assert_eq!(directory.snapshot()["stage"].s(), "stacks");
    assert_eq!(fs::read(&status).unwrap(), b"not-json");

    fs::remove_file(status).unwrap();
    assert!(analyze(&obj! { "capture_id" => identity() }).is_ok());
    assert_eq!(directory.snapshot()["state"].s(), "returned");
    assert!(!directory.path().join("stacks.evidence.json").exists());
}

#[test]
fn untrusted_identifiers_and_source_names_cannot_expand_the_snapshot() {
    let directory = Directory::new();
    for identity in [
        Value::Null,
        Value::from("/private/path".repeat(10_000)),
        Value::from("x".repeat(32)),
        obj! { "environment" => "private" },
    ] {
        let progress = Progress::new(directory.path(), &identity);
        progress
            .scope()
            .source("/private/source")
            .item(usize::MAX)
            .run(Stage::Addr2line, || {});
        let snapshot = directory.snapshot();
        assert!(snapshot["capture_id"].is_null());
        assert_eq!(snapshot["source"].s(), "none");
        assert_eq!(snapshot["item_index"], Value::from(usize::MAX));
        assert_eq!(snapshot.as_dict().unwrap().len(), 10);
        assert!(!json::dumps(&snapshot, json::Style::Compact).contains("private"));
    }
}

#[test]
fn unwritable_output_disables_diagnostics_and_preserves_the_original_error() {
    let directory = Directory::new();
    let blocked = directory.path().join("blocked");
    fs::write(&blocked, b"keep").unwrap();
    let identity = identity();
    let progress = Progress::new(&blocked, &identity);
    let error = progress
        .scope()
        .run(Stage::Stacks, || {
            Err::<(), _>(io::Error::new(io::ErrorKind::UnexpectedEof, "source error"))
        })
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    assert_eq!(error.to_string(), "source error");
    assert!(progress.failed.get());
    assert_eq!(fs::read(&blocked).unwrap(), b"keep");

    fs::remove_file(&blocked).unwrap();
    fs::create_dir(&blocked).unwrap();
    assert_eq!(progress.scope().run(Stage::Stacks, || 7), 7);
    assert_eq!(fs::read_dir(&blocked).unwrap().count(), 0);
}

#[test]
fn replacement_does_not_follow_a_retained_snapshot_symlink() {
    let directory = Directory::new();
    let retained = directory.path().join("retained.json");
    fs::write(&retained, b"untouched").unwrap();
    let snapshot = directory.path().join("report-stage.json");
    std::os::unix::fs::symlink(&retained, &snapshot).unwrap();
    let identity = identity();
    let progress = Progress::new(directory.path(), &identity);
    progress.scope().run(Stage::Stacks, || {});
    assert_eq!(fs::read(&retained).unwrap(), b"untouched");
    assert!(fs::symlink_metadata(snapshot).unwrap().is_file());
    assert_eq!(directory.snapshot()["state"].s(), "returned");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}
