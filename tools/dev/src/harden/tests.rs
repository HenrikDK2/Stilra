//! Tests of the harden ledger: dedupe, every input kind, status survival and the sanitizer filters.

use super::ledger::{Row, merge, render};
use super::sanitize::unsafe_modules;
use crate::common::testing::TempDir;
use std::collections::BTreeMap;

const ASAN: &str = "==1==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x1
    #0 0x55 in decode /src/frame.rs:10:5
    #1 0x56 in run /src/conn.rs:99:1
    #2 0x57 in main /src/main.rs:3:1
SUMMARY: AddressSanitizer: heap-buffer-overflow /src/frame.rs:10:5 in decode
";
const PANIC_LOG: &str =
    "thread 'main' panicked at libs/dbus/src/message.rs:77:9:\nindex out of bounds\n";
const JUNIT: &str = r#"<testsuites><testsuite name="s">
<testcase classname="pkg::a" name="boom"><failure message="x"/></testcase>
<testcase classname="pkg::a" name="flake"><flakyFailure message="x"/></testcase>
<testcase classname="pkg::a" name="later"><skipped/></testcase>
<testcase classname="pkg::a" name="fine"/></testsuite></testsuites>"#;
const CI: &str = "        FAIL [   0.1s] stilra-x tests::bad\n       FLAKY 2/3 [   0.2s] stilra-x tests::flaky\ntest io::slow ... ignored\n";
const AUDIT: &str = "| id | class | severity | file | cause |\n|---|---|---|---|---|\nA-1 | sec | high | libs/a.rs | unchecked length\nA-2 | bug | low | libs/b.rs | off by one | owner\n";

fn deny_line(code: &str, severity: &str, advisory: Option<&str>) -> String {
    let extra = advisory.map_or(String::new(), |id| {
        format!(r#","advisory":{{"id":"{id}","title":"bad"}}"#)
    });
    format!(
        r#"{{"type":"diagnostic","fields":{{"severity":"{severity}","code":"{code}","message":"m","labels":[{{"span":"time 0.1.0"}}]{extra}}}}}"#
    )
}

fn rows(dir: &TempDir, inputs: &[String]) -> BTreeMap<String, Row> {
    let (rows, bad) = merge(&dir.join("out.md"), inputs);
    assert!(bad.is_empty(), "unreadable: {bad:?}");
    rows
}

fn input(dir: &TempDir, name: &str, text: &str) -> String {
    dir.write(name, text).display().to_string()
}

#[test]
fn sanitizer_logs_dedupe_by_top_frames() {
    let dir = TempDir::new("harden-san");
    let shifted = ASAN.replace("frame.rs:10:5", "frame.rs:44:9");
    let found = rows(
        &dir,
        &[input(&dir, "a.log", ASAN), input(&dir, "b.log", &shifted)],
    );
    assert_eq!(found.len(), 1);
    let f = &found.values().next().unwrap().finding;
    assert_eq!(
        (f.class.as_str(), f.severity.as_str(), f.file.as_str()),
        ("sec", "high", "frame.rs")
    );
}

#[test]
fn panic_is_a_bug() {
    let dir = TempDir::new("harden-panic");
    let found = rows(&dir, &[input(&dir, "p.log", PANIC_LOG)]);
    let f = &found.values().next().unwrap().finding;
    assert_eq!(
        (f.class.as_str(), f.severity.as_str(), f.file.as_str()),
        ("bug", "medium", "message.rs")
    );
}

#[test]
fn junit_and_ci_log_report_fail_flaky_and_ignored() {
    let dir = TempDir::new("harden-tests");
    let found = rows(
        &dir,
        &[input(&dir, "j.xml", JUNIT), input(&dir, "ci.log", CI)],
    );
    let mut kinds: Vec<&str> = found.values().map(|r| r.finding.source.as_str()).collect();
    kinds.sort_unstable();
    assert_eq!(
        kinds,
        [
            "test:fail",
            "test:fail",
            "test:flaky",
            "test:flaky",
            "test:ignored",
            "test:ignored"
        ]
    );
}

#[test]
fn deny_json_keeps_error_diagnostics_only() {
    let dir = TempDir::new("harden-deny");
    let text = [
        deny_line("vulnerability", "error", Some("RUSTSEC-2099-0001")),
        deny_line("x", "note", None),
        "{}".into(),
    ]
    .join("\n");
    let found = rows(&dir, &[input(&dir, "deny.json", &text)]);
    assert_eq!(found.len(), 1);
    let f = &found.values().next().unwrap().finding;
    assert_eq!(
        (f.class.as_str(), f.severity.as_str(), f.source.as_str()),
        ("sec", "high", "cargo-deny")
    );
}

#[test]
fn audit_file_keeps_ids_and_evidence() {
    let dir = TempDir::new("harden-audit");
    let found = rows(&dir, &[input(&dir, "audit.md", AUDIT)]);
    assert_eq!(found["A-1"].finding.evidence, "cloud");
    assert_eq!(
        (
            found["A-2"].finding.evidence.as_str(),
            found["A-2"].finding.class.as_str()
        ),
        ("owner", "bug")
    );
    assert!(!found.contains_key("id"));
}

#[test]
fn crash_directory_uses_log_frames_else_input_bytes() {
    let dir = TempDir::new("harden-crash");
    dir.write("fuzz/dbus_message/crashes/crash-aa", [1u8, 2]);
    dir.write("fuzz/dbus_message/crashes/crash-bb", [1u8, 2, 3]);
    dir.write("fuzz/dbus_message/crashes/crash-bb.log", ASAN);
    dir.write("fuzz/dbus_message/crashes/oom-cc", [9u8]);
    let crashes = dir.join("fuzz/dbus_message/crashes").display().to_string();
    let found = rows(&dir, &[crashes]);
    assert_eq!(found.len(), 3);
    assert!(
        found
            .values()
            .all(|r| r.finding.source == "fuzz:dbus_message")
    );
}

#[test]
fn rerun_preserves_status() {
    let dir = TempDir::new("harden-rerun");
    let log = input(&dir, "a.log", ASAN);
    let (mut first, _) = merge(&dir.join("out.md"), std::slice::from_ref(&log));
    first.values_mut().next().unwrap().status = "fixed".into();
    dir.write("out.md", render(&first));
    let (again, _) = merge(&dir.join("out.md"), &[log]);
    assert_eq!(
        again
            .values()
            .map(|r| r.status.as_str())
            .collect::<Vec<_>>(),
        ["fixed"]
    );
}

#[test]
fn render_columns_and_order() {
    let dir = TempDir::new("harden-render");
    let found = rows(
        &dir,
        &[input(&dir, "audit.md", AUDIT), input(&dir, "a.log", ASAN)],
    );
    let text = render(&found);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[0],
        "| id | class sec/bug | severity | source | file | evidence cloud/owner | status |"
    );
    let severities: Vec<&str> = lines[2..]
        .iter()
        .map(|l| l.split('|').nth(3).unwrap().trim())
        .collect();
    assert_eq!(severities, ["high", "high", "low"]);
}

#[test]
fn unreadable_input_is_reported_and_pipes_cannot_break_rows() {
    let dir = TempDir::new("harden-bad");
    let (_, bad) = merge(
        &dir.join("o.md"),
        &[dir.join("missing.log").display().to_string()],
    );
    assert_eq!(bad.len(), 1);
    let audit = input(&dir, "a.md", "X-1 | bug | low | f.rs | a | b\n");
    let text = render(&rows(&dir, &[audit]));
    assert_eq!(text.lines().nth(2).unwrap().matches('|').count(), 8);
}

#[test]
fn unsafe_modules_skip_comments_and_collapse_roots() {
    let dir = TempDir::new("harden-unsafe");
    dir.write("src/lib.rs", "// unsafe in a comment\nfn a() {}\n");
    dir.write("src/ffi/mod.rs", "fn b() { unsafe { x() } }\n");
    dir.write("src/raw.rs", "unsafe fn c() {}\n");
    assert_eq!(unsafe_modules(dir.path()), ["ffi", "raw"]);
}
