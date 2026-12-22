//! Which stages a gate runs, and in which order.
mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use support::{Repo, Run};

/// Writes down each call; the command named in `.target/fails` fails.
const STAGE: &str = r#"#!/bin/sh
echo "$1" >> .target/calls
test "$1" != "$(cat .target/fails 2>/dev/null)"
"#;

/// A gate without journeys, and the commands of its stages in the order they started.
fn gate(fails: &str, flags: &[&str]) -> (Run, Vec<String>) {
    let repo = Repo::new("main", "gate");
    let tool = repo.dir.join("tools/scripts/dev/stilra-dev");
    repo.write("tools/scripts/dev/stilra-dev", STAGE);
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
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
fn the_ci_filters_are_checked_after_the_full_tests() {
    let (run, calls) = gate("", &[]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    let (last, first) = calls.split_last().unwrap();
    let mut first = first.to_vec();
    first.sort();
    assert_eq!(first, ["check-shipped", "lint", "test-crates"]);
    assert_eq!(last, "check-ci-filters");

    // Without the whole test build there is no list of all tests to compare with.
    for (fails, flags) in [("test-crates", &[][..]), ("", &["--changed"])] {
        let (_, calls) = gate(fails, flags);
        assert!(!calls.contains(&"check-ci-filters".into()), "{calls:?}");
    }
}

#[test]
fn a_failure_of_either_new_stage_fails_the_gate() {
    for (command, stage) in [
        ("check-shipped", "shipped"),
        ("check-ci-filters", "filters"),
    ] {
        let (run, _) = gate(command, &[]);
        assert_eq!(run.code, 1, "{}", run.stdout);
        assert!(
            run.stdout.contains(&format!("  {stage}  FAILED exit 1")),
            "{}",
            run.stdout
        );
    }
}
