//! Which stages a gate runs, and in which order.

use crate::support::{Repo, Run};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

/// Writes down each call; the command named in `.target/fails` fails.
const STAGE: &str = r#"#!/bin/sh
echo "$1" >> .target/calls
echo "$1 of $(cat .target/round 2>/dev/null)"
case $1 in test-crates) cat .target/round > .target/logs/test-crates.log 2>/dev/null ;; esac
test "$1" != "$(cat .target/fails 2>/dev/null)"
"#;

fn checkout() -> Repo {
    let repo = Repo::new("main", "gate");
    let tool = repo.dir.join("tools/scripts/dev/stilra-dev");
    repo.write("tools/scripts/dev/stilra-dev", STAGE);
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();

    repo
}

/// A gate without journeys, and the commands of its stages in the order they started.
fn gate(fails: &str, flags: &[&str]) -> (Run, Vec<String>) {
    run(&checkout(), fails, flags)
}

fn run(repo: &Repo, fails: &str, flags: &[&str]) -> (Run, Vec<String>) {
    repo.write(".target/fails", fails);
    let output = Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
        .args(["gate", "--no-cache", "--skip", "journey"])
        .args(flags)
        .env("CARGO_TARGET_DIR", ".target")
        .current_dir(&repo.dir)
        .output()
        .unwrap();
    let calls = fs::read_to_string(repo.dir.join(".target/calls")).unwrap();
    let run = Run {
        code: output.status.code().unwrap(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    };

    (run, calls.lines().map(str::to_owned).collect())
}

#[test]
fn the_test_list_is_checked_after_the_full_tests() {
    let (run, calls) = gate("", &[]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    let (last, first) = calls.split_last().unwrap();
    let mut first = first.to_vec();
    first.sort();
    assert_eq!(first, ["check-shipped", "lint", "test-crates"]);
    assert_eq!(last, "check-test-list");

    // Without the whole test build there is no list of all tests to compare with.
    for (fails, flags) in [("test-crates", &[][..]), ("", &["--changed"])] {
        let (_, calls) = gate(fails, flags);
        assert!(!calls.contains(&"check-test-list".into()), "{calls:?}");
    }
}

#[test]
fn a_failure_of_either_new_stage_fails_the_gate() {
    for (command, stage) in [("check-shipped", "shipped"), ("check-test-list", "list")] {
        let (run, _) = gate(command, &[]);
        assert_eq!(run.code, 1, "{}", run.stdout);
        assert!(
            run.stdout.contains(&format!("  {stage:8} FAILED exit 1")),
            "{}",
            run.stdout
        );
    }
}

#[test]
fn the_logs_of_a_failed_gate_stay_until_the_next_failure() {
    let repo = checkout();
    let kept =
        |name: &str| fs::read_to_string(repo.dir.join(".target/logs/failed-gate").join(name));
    // Not of this gate: no evidence.
    repo.write(".target/logs/test-crates-doc.log", "old");
    let old = fs::File::options()
        .write(true)
        .open(repo.dir.join(".target/logs/test-crates-doc.log"))
        .unwrap();
    old.set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();

    repo.write(".target/round", "first");
    let (first, _) = run(&repo, "test-crates", &[]);
    assert!(first.stdout.contains("failed-gate"), "{}", first.stdout);
    repo.write(".target/round", "second");
    let (second, _) = run(&repo, "", &[]);
    assert_eq!(second.code, 0, "{}", second.stdout);
    assert!(!second.stdout.contains("failed-gate"), "{}", second.stdout);

    assert_eq!(kept("test-crates.log").unwrap(), "first");
    assert_eq!(kept("gate-tests.log").unwrap(), "test-crates of first\n");
    assert!(kept("gate-summary.log").unwrap().contains("gate FAILED"));
    assert!(kept("gate-list.log").is_err() && kept("test-crates-doc.log").is_err());

    repo.write(".target/round", "third");
    run(&repo, "check-test-list", &[]);
    assert_eq!(kept("test-crates.log").unwrap(), "third");
    assert!(kept("gate-list.log").is_ok());
}

#[test]
fn disabling_gate_cache_also_disables_binary_passes() {
    let repo = checkout();
    repo.write(
        "tools/scripts/dev/stilra-dev",
        &STAGE.replace("echo \"$1\" >>", "echo \"$*\" >>"),
    );
    let (_, calls) = run(&repo, "", &[]);
    assert!(
        calls.iter().any(|c| c == "test-crates --no-cache"),
        "{calls:?}"
    );
}
