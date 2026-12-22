//! Ports of the former session_diagnostics_test.py cases.

use std::cell::RefCell;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;
use stilra_tool_common::json::Json;
use stilra_tool_common::rx::Regex;
use stilra_tool_common::testing::TempDir;
use stilra_vmtest::diagnostics::{
    COMMAND_BYTES, Capture, MAX_THREADS, collect, process_state, run_command, run_within,
};
use stilra_vmtest::jsonout::Value;
use stilra_vmtest::wait_event::{Outcome, failure_report, follow};

fn words(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn lines(items: &[&str]) -> mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();

    for item in items {
        sender.send(format!("{item}\n").into_bytes()).unwrap();
    }

    receiver
}

#[test]
fn success_performs_only_the_original_wait() {
    let pattern = Regex::new("expected event").unwrap();

    assert_eq!(
        follow(
            &lines(&["other", "an expected event here"]),
            &pattern,
            Duration::from_secs(5)
        ),
        Outcome::Matched
    );
}

#[test]
fn end_anchored_pattern_matches_a_newline_terminated_line() {
    let pattern = Regex::new(r"category=renderer msg=failed for dev_t \d+; composing$").unwrap();

    assert_eq!(
        follow(
            &lines(&["category=renderer msg=failed for dev_t 57984; composing"]),
            &pattern,
            Duration::from_secs(5)
        ),
        Outcome::Matched
    );
}

#[test]
fn end_of_journal_and_expiry_are_distinct() {
    let pattern = Regex::new("never").unwrap();
    let (sender, open) = mpsc::channel::<Vec<u8>>();

    assert_eq!(
        follow(&lines(&["other"]), &pattern, Duration::from_secs(5)),
        Outcome::Ended
    );
    assert_eq!(
        follow(&open, &pattern, Duration::from_millis(50)),
        Outcome::Expired
    );
    drop(sender);
}

#[test]
fn nonzero_collector_cannot_replace_the_original_failure() {
    let calls = RefCell::new(Vec::new());
    let runner = |command: &str, limit: Duration| {
        calls.borrow_mut().push((command.to_string(), limit));

        Ok((124, "collector timed out".to_string()))
    };
    let report = failure_report("original journal\n", &words(&["/collector"]), &runner);

    assert!(report.starts_with("original journal\n"));
    assert!(report.contains("session diagnostics exit=124; shared guest/session-diagnostics.json"));
    let calls = calls.borrow();
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0]
            .0
            .starts_with("timeout --kill-after=2s 20s '/collector' collect")
            || calls[0]
                .0
                .starts_with("timeout --kill-after=2s 20s /collector collect")
    );
    assert_eq!(calls[0].1, Duration::from_secs(25));
}

#[test]
fn collector_exception_cannot_replace_the_original_failure() {
    let runner = |_: &str, _: Duration| Err(io::Error::other("collector unavailable"));
    let report = failure_report("original journal\n", &words(&["/collector"]), &runner);

    assert_eq!(
        report,
        "original journal\nsession diagnostics unavailable (OSError)\n"
    );
}

#[test]
fn command_output_is_bounded() {
    let result = run_command(&words(&[
        "sh",
        "-c",
        "head -c 131072 /dev/zero | tr '\\0' x",
    ]));

    assert_eq!(
        result.get("text"),
        Some(&Value::Str("x".repeat(COMMAND_BYTES)))
    );
    assert_eq!(result.get("truncated"), Some(&Value::Bool(true)));
}

#[test]
fn command_timeout_is_bounded() {
    let result = run_within(&words(&["sh", "-c", "echo started; sleep 60"]), "0.3s");

    assert_eq!(result.get("status"), Some(&Value::Int(124)));
    assert!(matches!(result.get("text"), Some(Value::Str(text)) if text.contains("started")));
}

#[test]
fn process_snapshot_omits_environment_and_arguments_and_limits_threads() {
    let root = TempDir::new("diagnostics-proc");
    root.write("123/comm", "stilra-wm\n");
    root.write("123/status", "State:\tS (sleeping)\nThreads:\t20\n");
    root.write("123/environ", "PRIVATE_ENVIRONMENT");
    root.write("123/cmdline", "PRIVATE_ARGUMENTS");

    for number in 123..143 {
        for field in ["comm", "wchan", "syscall", "stack"] {
            root.write(format!("123/task/{number}/{field}"), "sample");
        }
    }

    let uid = std::fs::metadata(root.path().join("123")).unwrap().uid();
    let result = process_state(root.path(), Some(uid)).unwrap();
    let Some(Value::Arr(processes)) = result.get("processes") else {
        panic!("no processes")
    };
    let Some(Value::Arr(threads)) = processes[0].get("threads") else {
        panic!("no threads")
    };

    assert_eq!(threads.len(), MAX_THREADS);
    assert_eq!(
        processes[0].get("threads_truncated"),
        Some(&Value::Bool(true))
    );
    assert!(!result.pretty().contains("PRIVATE_"));
}

#[test]
fn snapshot_is_saved_before_slow_commands_and_after_each_result() {
    let directory = TempDir::new("diagnostics-save");
    let path = directory.path().join("session-diagnostics.json");
    let observed = RefCell::new(Vec::new());
    let command = |_: &[String]| {
        let current = Json::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(current.get("complete").as_bool(), Some(false));
        observed
            .borrow_mut()
            .push(current.get("commands").fields().len());

        Value::obj([
            ("status", 1i64.into()),
            ("text", "unavailable".into()),
            ("truncated", false.into()),
        ])
    };
    let processes = || Ok(Value::obj([("processes", Value::Arr(vec![]))]));
    let drm = || Ok(Value::obj([("connectors", Value::Arr(vec![]))]));
    let capture = Capture {
        processes: &processes,
        drm: &drm,
        command: &command,
    };
    let mut output = Vec::new();

    collect(directory.path(), &capture, &mut output).unwrap();

    assert_eq!(*observed.borrow(), vec![0, 1, 2, 3]);
    assert_eq!(
        Json::parse(&std::fs::read_to_string(&path).unwrap())
            .unwrap()
            .get("complete")
            .as_bool(),
        Some(true)
    );
    assert!(
        String::from_utf8(output)
            .unwrap()
            .starts_with("Bounded excerpt; full evidence: ")
    );
    assert!(Path::new(&path).is_file());
}
