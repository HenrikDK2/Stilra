#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::json::{self, Value};
use std::process::{Command, Output};

fn invoke(flag: Option<&str>, case: &str) -> Output {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "diagnostics::tests::diagnostic_subprocess_fixture",
            "--nocapture",
        ])
        .env("PROFILE_DIAGNOSTIC_FIXTURE", case)
        .env_remove("STILRA_PROFILE_DIAGNOSTICS");
    if let Some(flag) = flag {
        command.env("STILRA_PROFILE_DIAGNOSTICS", flag);
    }
    command.output().unwrap()
}

fn rows(output: &Output) -> Vec<Value> {
    String::from_utf8(output.stderr.clone())
        .unwrap()
        .lines()
        .map(|line| {
            assert!(line.len() < 512);
            let json = line.strip_prefix("profile-diagnostic ").unwrap();
            json::parse(json.as_bytes()).unwrap()
        })
        .collect()
}

#[test]
fn only_explicit_opt_in_emits_diagnostics() {
    for flag in [None, Some("0"), Some("true"), Some("01")] {
        let output = invoke(flag, "scope");
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
    }
    let output = invoke(Some("1"), "scope");
    assert!(output.status.success());
    let rows = rows(&output);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["event"].s(), "begin");
    assert_eq!(rows[1]["event"].s(), "end");
    assert_eq!(rows[0]["span"], rows[1]["span"]);
    for row in &rows {
        assert_eq!(row["stage"].s(), "finalization");
        assert_eq!(row["schema_version"].i(), 1);
        for name in [
            "span",
            "monotonic_ns",
            "pid",
            "process_cpu_ns",
            "child_pid",
            "exit_code",
        ] {
            assert!(row[name].is_int(), "{name}");
        }
        assert_eq!(row.as_dict().unwrap().len(), 9);
        assert!(row["monotonic_ns"].i() > 0);
        assert!(row["pid"].i() > 0);
    }
    assert!(rows[1]["monotonic_ns"].i() >= rows[0]["monotonic_ns"].i());
    assert!(rows[1]["process_cpu_ns"].i() >= rows[0]["process_cpu_ns"].i());
}

#[test]
fn begin_is_flushed_before_an_abrupt_failure() {
    let output = invoke(Some("1"), "exit");
    assert_eq!(output.status.code(), Some(23));
    let rows = rows(&output);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["event"].s(), "begin");
}

#[test]
fn command_exit_precedes_pipe_joins_without_retaining_arguments_or_output() {
    let output = invoke(Some("1"), "command");
    assert!(output.status.success());
    let rows = rows(&output);
    let exited = rows
        .iter()
        .position(|row| row["event"].s() == "child-exit")
        .unwrap();
    assert_eq!(rows[exited]["exit_code"].i(), 7);
    assert!(rows[exited]["child_pid"].i() > 0);
    for stage in [
        "command-stdin-join",
        "command-stdout-join",
        "command-stderr-join",
    ] {
        let joined = rows
            .iter()
            .position(|row| row["stage"].s() == stage)
            .unwrap();
        assert!(joined > exited);
    }

    assert!(
        !String::from_utf8(output.stderr)
            .unwrap()
            .contains("private-marker")
    );
}

#[test]
fn output_has_a_fixed_event_budget() {
    let output = invoke(Some("1"), "budget");
    assert!(output.status.success());
    let rows = rows(&output);
    assert_eq!(rows.len(), MAX_EVENTS + 1);
    assert_eq!(rows.last().unwrap()["event"].s(), "limit");
}

#[test]
fn diagnostic_subprocess_fixture() {
    let Ok(case) = std::env::var("PROFILE_DIAGNOSTIC_FIXTURE") else {
        return;
    };

    match case.as_str() {
        "scope" => during(Stage::Finalization, || ()),
        "exit" => {
            let _scope = stage(Stage::Finalization);
            std::process::exit(23);
        }
        "command" => {
            let output = crate::perf::command(
                &[
                    "sh",
                    "-c",
                    r#"IFS= read -r marker && [ "$marker" = "$1" ] || exit 1
                       printf '%s' "$marker"
                       printf '%s' "$marker" >&2
                       exit 7"#,
                    "diagnostic-fixture",
                    "private-marker",
                ],
                Some("private-marker\n"),
            );
            assert_eq!(output.returncode, 7);
            assert_eq!(output.stdout, "private-marker");
            assert_eq!(output.stderr, "private-marker");
        }
        "budget" => {
            for _ in 0..MAX_EVENTS {
                during(Stage::Finalization, || ());
            }
        }
        _ => panic!("unknown fixture"),
    }
}
