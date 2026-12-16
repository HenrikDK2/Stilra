//! Stale-state errors must prevent startup before any compositor is spawned.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

struct Fixture(PathBuf);

/// The directory of the host's coreutils: fixtures run with a cleared environment, and a
/// sandbox has no `/bin/mkdir`, so they find their tools through `FIXTURE_TOOLS`.
fn fixture_tools() -> std::path::PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .find(|dir| dir.join("mkdir").is_file() && dir.join("sleep").is_file())
        .expect("coreutils (mkdir, sleep) on PATH")
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("stilra-stale-state-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let runtime = root.join("runtime");
        fs::create_dir(&runtime).unwrap();
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
        fs::create_dir(runtime.join("process.json")).unwrap();
        let profile = root.join("target/bench-fast");
        fs::create_dir_all(&profile).unwrap();
        symlink(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/session_publication/wm.sh"),
            profile.join("wm"),
        )
        .unwrap();

        Self(root)
    }

    fn invoke(&self) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_stilra-launch"))
            .args(["session", "start"])
            .current_dir(&self.0)
            .env_clear()
            .env("FIXTURE_TOOLS", fixture_tools())
            .env("CARGO_TARGET_DIR", self.0.join("target"))
            .env("WM_SESSION_DIR", self.0.join("runtime"))
            .env("SESSION_PUBLICATION_MARKER", self.0.join("spawned"))
            .env("SESSION_PUBLICATION_EXIT_AFTER_READY", "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);

        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= deadline {
                child.kill().unwrap();
                let output = child.wait_with_output().unwrap();
                panic!("session publication timed out: {output:?}");
            }

            std::thread::sleep(Duration::from_millis(5));
        }

        child.wait_with_output().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn stale_state_removal_failure_prevents_child_start() {
    let fixture = Fixture::new();
    let state = fixture.0.join("runtime/process.json");
    let output = fixture.invoke();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(
        error.contains(&format!("remove stale session state {}", state.display())),
        "{error}"
    );
    assert!(!fixture.0.join("spawned").exists());
    assert!(!fixture.0.join("runtime/stderr").exists());
    assert!(state.is_dir());
}

fn check_cli_case(case: &str) {
    let output = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/session_publication/cases.py"))
        .arg(env!("CARGO_BIN_EXE_stilra-launch"))
        .arg(case)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn publication_failure_after_readiness_reaps_the_owned_child() {
    check_cli_case("publication-failure");
}

#[test]
fn detached_session_starts_and_stops() {
    check_cli_case("start-stop");
}
