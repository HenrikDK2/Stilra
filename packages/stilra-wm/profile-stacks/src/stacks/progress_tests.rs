//! The stage diagnostic as the perf decoder and the stacks analyzer report it.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use crate::json::{self, Value};
use crate::obj;
use crate::progress::Progress;
use std::fs;
use std::path::Path;

struct Directory(stilra_os_files::file_tree::Stage);

impl Directory {
    fn new() -> Self {
        Self(
            stilra_os_files::file_tree::Stage::with_prefix(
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
    let expected = crate::files::read_json(&status).unwrap_err().to_string();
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
