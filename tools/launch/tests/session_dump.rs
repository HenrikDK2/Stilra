//! `session dump` from inside `session run` must not wait on the control lock `run` took.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use stilra_tool_common::testing::TempDir;

#[test]
fn dump_inside_run_does_not_deadlock() {
    let root = TempDir::new("stilra-dump-in-run");
    fs::create_dir(root.join(".git")).unwrap();
    let runtime = root.join("runtime");
    fs::create_dir(&runtime).unwrap();
    fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
    let profile = root.join("target/bench-fast");
    fs::create_dir_all(&profile).unwrap();
    symlink(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/session_publication/wm.sh"),
        profile.join("stilra-wm"),
    )
    .unwrap();
    fs::create_dir_all(root.join("tools/fixtures")).unwrap();
    fs::write(root.join("tools/fixtures/standard-config"), "{wallpaper}\n").unwrap();
    let tools = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .find(|dir| dir.join("mv").is_file() && dir.join("sleep").is_file())
        .expect("coreutils on PATH");
    let launch = env!("CARGO_BIN_EXE_stilra-launch");
    let mut child = Command::new(launch)
        .args(["session", "run", launch, "session", "dump"])
        .current_dir(root.path())
        .env_clear()
        .env("PATH", &tools)
        .env("FIXTURE_TOOLS", &tools)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .env("WM_SESSION_DIR", &runtime)
        .env("SESSION_DUMP_FIXTURE", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);

    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            child.kill().unwrap();
            let output = child.wait_with_output().unwrap();
            panic!("session dump deadlocked inside session run: {output:?}");
        }

        std::thread::sleep(Duration::from_millis(20));
    }

    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(runtime.join("frame.ppm").is_file());
}
