#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]
use super::*;
use crate::evidence::testing::{directory, document, write};
use crate::list;
use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt;

#[test]
fn sidecar_reader_preserves_python_filesystem_errors_and_parse_errors() {
    let area = directory();
    let path = area.path().join("sidecar.json");
    let (capture, boot) = (Value::from("capture"), Value::from("boot"));
    assert_eq!(
        read_sidecar(&path, &capture, &boot),
        Err(format!(
            "[Errno 2] No such file or directory: {}",
            crate::py::repr_str(&path.display().to_string())
        )),
    );
    assert_eq!(
        read_sidecar(area.path(), &capture, &boot),
        Err(format!(
            "[Errno 21] Is a directory: {}",
            crate::py::repr_str(&area.path().display().to_string())
        )),
    );
    fs::write(&path, b"{").unwrap();
    assert_eq!(
        read_sidecar(&path, &capture, &boot),
        Err(json::parse(b"{").unwrap_err().to_string())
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
fn sidecars_keep_discovery_errors_lossy_names_and_stack_exclusion() {
    let area = directory();
    for name in ["z", "stacks", "a", "collector", ".hidden"] {
        let mut document = document();
        document.set(
            "records",
            list![obj! { "kind" => "marker", "name" => name }],
        );
        write(
            &area.path().join(format!("{name}.evidence.json")),
            &document,
        );
    }
    fs::write(area.path().join("bad.evidence.json"), b"{").unwrap();
    write(
        &area
            .path()
            .join(OsString::from_vec(b"\xff.evidence.json".to_vec())),
        &document(),
    );
    let (capture, boot) = (Value::from("capture"), Value::from("boot"));
    let (records, rejected) = sidecars(area.path(), &capture, &boot).unwrap();
    let names: Vec<_> = records.iter().map(|row| row["name"].s()).collect();
    assert_eq!(names, [".hidden", "a", "collector", "z"]);
    let rejected: Vec<_> = rejected.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(rejected, ["bad.evidence.json", "\u{fffd}.evidence.json"]);
    assert_eq!(
        sidecars(&area.path().join("missing"), &capture, &boot)
            .unwrap_err()
            .kind(),
        io::ErrorKind::NotFound
    );
}

#[test]
fn stale_later_products_are_not_stack_inputs() {
    let area = directory();
    for name in ["frames", "services", "collector"] {
        let mut item = document();
        item.set("source", name);
        item.set("records", list![obj! {"kind"=>"stack-input-window"}]);
        write(&area.path().join(format!("{name}.evidence.json")), &item);
    }

    assert!(
        sidecars(area.path(), &"capture".into(), &"boot".into())
            .unwrap()
            .0
            .is_empty()
    );
}
