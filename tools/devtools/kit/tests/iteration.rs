//! Exercise the real kit in a temporary checkout. Fake Cargo records the timed inputs.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

const ORIGINAL: &str = "pub fn show() {\n    println!(\"hello\");\n}\n";

struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("iteration-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let repo = Self(path);
        fs::create_dir_all(repo.0.join("widget/src")).unwrap();
        fs::write(repo.0.join(".gitignore"), "/target/\n").unwrap();
        fs::write(
            repo.0.join("widget/Cargo.toml"),
            "[package]\nname = \"widget\"\n",
        )
        .unwrap();
        fs::write(repo.0.join("widget/src/lib.rs"), ORIGINAL).unwrap();
        let cargo = repo.0.join("cargo");
        fs::write(
            &cargo,
            r#"#!/bin/sh
set -eu
[ "$1" != --version ] || { echo cargo; exit; }
test "$PWD" != "$CALLER"
test "$CARGO_TARGET_DIR" = "$PWD/.target"
echo "$* $(wc -l < widget/src/lib.rs)" >> "$CALLER/target/calls"
if grep -q black_box widget/src/lib.rs && [ -n "${FAIL:-}" ]; then echo "edit failed"; exit 9; fi
"#,
        )
        .unwrap();
        fs::set_permissions(cargo, fs::Permissions::from_mode(0o755)).unwrap();
        for args in [["init", "-q"], ["add", "."], ["commit", "-qmtest"]] {
            assert!(
                Command::new("git")
                    .current_dir(&repo.0)
                    .env("GIT_AUTHOR_NAME", "Test")
                    .env("GIT_COMMITTER_NAME", "Test")
                    .env("GIT_AUTHOR_EMAIL", "test@example.org")
                    .env("GIT_COMMITTER_EMAIL", "test@example.org")
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        repo
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_kit"));
        cmd.current_dir(&self.0)
            .env("KIT_ROOT", &self.0)
            .env("CALLER", &self.0)
            .env_remove("KIT_REPORT")
            .env(
                "PATH",
                format!("{}:{}", self.0.display(), std::env::var("PATH").unwrap()),
            )
            .env("CARGO_TARGET_DIR", self.0.join("caller-target"))
            .args([
                "iteration",
                "--body",
                "widget/src/lib.rs:show",
                "--runs",
                "2",
            ]);
        cmd
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn each_step_starts_clean_then_shifts_lines_in_scratch() {
    let repo = Repo::new("shift");
    let result = repo.command().output().unwrap();
    assert!(result.status.success(), "{result:?}");
    let calls = fs::read_to_string(repo.0.join("target/calls")).unwrap();
    let lengths: Vec<_> = calls
        .lines()
        .map(|line| line.split_whitespace().last().unwrap())
        .collect();
    assert_eq!(lengths, ["3", "4", "5", "3", "4", "5"]);
    assert!(calls.contains("check --locked"));
    assert!(calls.contains("nextest run"));
    assert_eq!(
        fs::read_to_string(repo.0.join("widget/src/lib.rs")).unwrap(),
        ORIGINAL
    );
}

#[test]
fn failure_stops_the_run_and_resyncs_after_interruption() {
    let repo = Repo::new("failure");
    let failed = repo.command().env("FAIL", "1").output().unwrap();
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stdout).contains("edit failed"));
    assert_eq!(
        fs::read_to_string(repo.0.join("widget/src/lib.rs")).unwrap(),
        ORIGINAL
    );
    let scratch = repo.0.join("target/iteration/tree/widget/src/lib.rs");
    fs::write(&scratch, "stale probe").unwrap();
    assert!(repo.command().output().unwrap().status.success());
    assert_eq!(fs::read_to_string(scratch).unwrap(), ORIGINAL);
}

#[test]
fn empty_or_ambiguous_measurements_are_errors() {
    let repo = Repo::new("bad");
    for flag in ["--runs", "--unknown"] {
        assert!(
            !repo
                .command()
                .args([flag, "0"])
                .output()
                .unwrap()
                .status
                .success()
        );
    }

    fs::write(repo.0.join("widget/src/lib.rs"), ORIGINAL.repeat(2)).unwrap();
    assert!(!repo.command().output().unwrap().status.success());
    assert!(!repo.0.join("target/calls").exists());
}
