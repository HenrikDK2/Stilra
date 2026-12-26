//! Log guard, problem summary, relay wait and JSON output behaviour.

use std::collections::HashMap;
use std::time::Duration;
use stilra_tool_common::testing::TempDir;
use stilra_vmtest::guard::{Guard, Rule, full};
use stilra_vmtest::jsonout::Value;
use stilra_vmtest::problems::{rows, summary};
use stilra_vmtest::relay::wait_text;

const WARN: &str = "level=Warn component=wm category=input msg=slow device";

fn guard(root: &TempDir, daemon: &[(&str, &str)]) -> Guard {
    let warnings: HashMap<_, _> = daemon
        .iter()
        .map(|(name, pattern)| (name.to_string(), full(pattern).unwrap()))
        .collect();

    Guard::new(vec![root.path().to_path_buf()], warnings).unwrap()
}

fn rule(category: &str, pattern: &str, level: &str) -> Rule {
    Rule {
        category: category.into(),
        pattern: full(pattern).unwrap(),
        level: level.into(),
    }
}

fn append(root: &TempDir, name: &str, text: &str) {
    use std::io::Write;
    let path = root.path().join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
}

#[test]
fn unexpected_warning_fails_with_step_and_file() {
    let root = TempDir::new("guard-warn");
    let mut guard = guard(&root, &[]);
    append(&root, "wm.log", &format!("wall=1 {WARN}\n"));

    assert_eq!(
        guard.scan().unwrap_err(),
        format!("start greeter [wm.log] wall=1 {WARN}")
    );
}

#[test]
fn rules_excuse_warnings_but_errors_need_their_level() {
    let root = TempDir::new("guard-rules");
    let mut guard = guard(&root, &[]);
    guard
        .begin("typing", vec![rule("input", "slow .*", "Warn")])
        .unwrap();
    append(&root, "wm.log", &format!("wall=1 {WARN}\n"));
    assert!(guard.scan().is_ok());
    append(
        &root,
        "wm.log",
        "wall=2 level=Error component=wm category=input msg=slow device\n",
    );
    assert!(guard.scan().is_err());
}

#[test]
fn partial_lines_wait_for_their_newline() {
    let root = TempDir::new("guard-partial");
    let mut guard = guard(&root, &[]);
    append(
        &root,
        "wm.log",
        "wall=1 level=Warn component=wm category=input msg=sl",
    );
    assert!(guard.scan().is_ok());
    append(&root, "wm.log", "ow device\n");
    assert!(guard.scan().is_err());
}

#[test]
fn panics_count_only_in_app_logs() {
    let root = TempDir::new("guard-apps");
    let mut guard = guard(&root, &[]);
    append(&root, "wm.log", "thread panicked at main.rs\n");
    assert!(guard.scan().is_ok());
    append(&root, "apps/firefox.log", "thread panicked at main.rs\n");
    assert!(guard.scan().unwrap_err().contains("[firefox.log]"));
}

#[test]
fn daemon_problems_fail_unless_allowed() {
    let root = TempDir::new("guard-daemon");
    let mut guard = guard(&root, &[("greetd.log", r"W 12:00 known .*")]);
    append(&root, "greetd.log", "W 12:00 known issue\nI 12:01 fine\n");
    assert!(guard.scan().is_ok());
    append(&root, "greetd.log", "E 12:02 new problem\n");
    assert!(guard.scan().unwrap_err().contains("[greetd.log]"));
}

#[test]
fn summary_groups_the_latest_session_by_category() {
    let root = TempDir::new("problems");
    root.write(
        "wm.log",
        "wall=1.0 mono_ns=1 level=Info component=wm category=startup session=s1 commit=abc msg=starting\n\
         wall=2.0 mono_ns=1 level=Info component=wm category=renderer renderer=gles msg=picked\n\
         wall=2.5 mono_ns=1 level=Info component=wm category=output name=HDMI-1 width=800 height=600 msg=output ready\n\
         wall=3.0 mono_ns=1 level=Warn component=wm category=input msg=first\n\
         wall=4.0 mono_ns=1 level=Error component=wm category=input msg=second\n",
    );
    root.write(
        "crash-1.log",
        "wall=9.0 level=Error component=wm category=crash msg=ignored\n",
    );
    let found = rows(root.path()).unwrap();

    assert_eq!(found.len(), 5);
    let text = summary(&found, "");
    assert!(
        text.starts_with("Session s1 | Build abc | Renderer gles | Outputs HDMI-1 800x600\n"),
        "{text}"
    );
    assert!(
        text.contains(
            "[input]\nwall=3.0 mono_ns=1 level=Warn component=wm category=input msg=first\nwall=4.0"
        ),
        "{text}"
    );
    assert!(!summary(&found, "error").contains("msg=first"));
}

#[test]
fn relay_waits_for_text() {
    let root = TempDir::new("relay");
    assert!(
        wait_text(
            &root.path().join("session.log"),
            "denied=true",
            Duration::from_millis(100)
        )
        .is_err()
    );
    root.write("session.log", "x denied=true msg=greetd reply\n");
    assert!(
        wait_text(
            &root.path().join("session.log"),
            "denied=true msg=greetd reply\n",
            Duration::from_secs(2)
        )
        .is_ok()
    );
}

#[test]
fn json_output_matches_python_dumps() {
    let value = Value::obj([
        ("a", 1usize.into()),
        ("b", Value::Arr(vec![true.into(), Value::Null, "é".into()])),
    ]);

    assert_eq!(value.compact(), r#"{"a": 1, "b": [true, null, "\u00e9"]}"#);
    assert_eq!(
        value.pretty(),
        "{\n  \"a\": 1,\n  \"b\": [\n    true,\n    null,\n    \"\\u00e9\"\n  ]\n}"
    );
}

#[test]
fn final_scan_reads_partial_records_and_rejects_unreadable_logs() {
    let root = TempDir::new("log-final");
    let mut scanner = guard(&root, &[]);
    append(&root, "wm.log", WARN);
    scanner.scan().unwrap();
    assert!(scanner.finish().unwrap_err().contains(WARN));
    std::fs::create_dir(root.path().join("bad.log")).unwrap();
    assert!(scanner.scan().is_err());
    assert!(rows(root.path()).is_err());
    assert!(rows(&root.path().join("absent")).is_err());
}

#[test]
fn tied_rows_stay_in_file_order_and_invalid_levels_fail() {
    let root = TempDir::new("log-order");
    root.write("a.log", "wall=2 msg=first\nwall=2 msg=second");
    root.write("b.log", "wall=2 msg=last");
    assert_eq!(
        rows(root.path()).unwrap(),
        ["wall=2 msg=first", "wall=2 msg=second", "wall=2 msg=last"]
    );
    assert!(stilra_vmtest::problems::run(&["--level".into(), "typo".into()]).is_err());
}

#[test]
fn capture_drains_large_output_and_times_out_inherited_descriptors() {
    use std::process::Command;
    use stilra_vmtest::{diagnostics::COMMAND_BYTES, proc::capture};
    let mut command = Command::new("head");
    command.args(["-c", "1048576", "/dev/zero"]);
    let result = capture(command, Duration::from_secs(5)).unwrap();
    assert_eq!(result.status, Some(0));
    assert_eq!(result.bytes.len(), COMMAND_BYTES);
    let mut command = Command::new("sh");
    command.args(["-c", "printf ready; sleep 60 &"]);
    let result = capture(command, Duration::from_secs(1)).unwrap();
    assert!(result.timed_out);
    assert_eq!(result.bytes, b"ready");
}
