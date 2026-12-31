#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::testing::{directory, document, write};
use super::*;
use crate::list;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;

#[test]
fn complete_requires_zero_int_loss() {
    let loss = obj! { "dropped" => 0, "overwritten" => 0, "lane_exhausted" => 0 };
    let mut coverage = obj! { "status" => "complete", "loss" => loss };
    assert!(complete(&coverage));
    coverage.set(
        "loss",
        obj! { "dropped" => 0, "overwritten" => Value::Null, "lane_exhausted" => 0 },
    );
    assert!(!complete(&coverage));
    assert!(!complete(&Value::Null));
}

#[test]
fn sidecar_reader_preserves_filesystem_parse_and_validation_errors() {
    let area = directory();
    let path = area.path().join("sidecar.json");
    let (capture, boot) = (Value::from("capture"), Value::from("boot"));
    let missing = fs::read(&path).unwrap_err().to_string();
    assert_eq!(read_sidecar(&path, &capture, &boot), Err(missing));
    assert_eq!(
        read_sidecar(area.path(), &capture, &boot),
        Err(format!(
            "[Errno 21] Is a directory: {}",
            py::repr_str(&area.path().display().to_string())
        )),
    );
    fs::write(&path, b"{").unwrap();
    assert_eq!(
        read_sidecar(&path, &capture, &boot),
        Err(json::parse(b"{").unwrap_err().to_string()),
    );
    write(&path, &Value::Null);
    assert_eq!(
        read_sidecar(&path, &capture, &boot),
        Err(format!("{}: expected an evidence object", path.display()))
    );
    let document = document();
    write(&path, &document);
    assert_eq!(read_sidecar(&path, &capture, &boot), Ok(document));
}

#[test]
fn sidecar_reader_keeps_exact_capture_and_boot_equality() {
    let area = directory();
    let path = area.path().join("sidecar.json");
    for field in ["capture_id", "boot_id"] {
        let mut document = document();
        document.set(field, Value::Float(1.0));
        let mut expected = document.clone();
        expected.set(field, 1);
        write(&path, &document);
        assert_eq!(
            read_sidecar(&path, &expected["capture_id"], &expected["boot_id"]),
            Err(format!("{}: incompatible {field}", path.display())),
        );
    }
}

#[test]
fn sidecars_sort_exclude_collector_and_skip_non_utf8_names() {
    let area = directory();
    let document = document();
    for name in [
        "z.evidence.json",
        "stacks.evidence.json",
        "a.evidence.json",
        "collector.evidence.json",
        ".hidden.evidence.json",
        "ignored.json",
    ] {
        write(&area.path().join(name), &document);
    }
    fs::write(area.path().join("bad.evidence.json"), b"{").unwrap();
    let invalid_name = OsString::from_vec(b"\xff.evidence.json".to_vec());
    write(&area.path().join(invalid_name), &document);
    let report = sidecars(area.path(), &document);
    let names: Vec<_> = report["accepted"]
        .items()
        .iter()
        .map(|row| row["file"].s())
        .collect();
    assert_eq!(
        names,
        [
            ".hidden.evidence.json",
            "a.evidence.json",
            "stacks.evidence.json",
            "z.evidence.json"
        ]
    );
    assert_eq!(report["accepted"].items()[0]["coverage"], obj! {});
    let rejected: Vec<_> = report["rejected"]
        .entries()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(rejected, ["bad.evidence.json"]);
    assert_eq!(
        sidecars(&area.path().join("missing"), &document),
        obj! { "accepted" => list![], "rejected" => obj! {} }
    );
}
