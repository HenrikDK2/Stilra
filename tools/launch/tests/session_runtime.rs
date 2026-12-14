//! Runtime privacy is checked before session control or state files are opened.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

struct Runtime {
    root: PathBuf,
    path: PathBuf,
}

impl Runtime {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "stilra-runtime-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self {
            path: root.join("runtime"),
            root,
        }
    }

    fn invoke(&self) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_stilra-launch"))
            .args(["session", "invalid-runtime-test-command"])
            .current_dir(&self.root)
            .env_clear()
            .env("CARGO_TARGET_DIR", self.root.join("target"))
            .env("WM_SESSION_DIR", &self.path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);

        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= deadline {
                child.kill().unwrap();
                let output = child.wait_with_output().unwrap();
                panic!("runtime validation timed out: {output:?}");
            }

            std::thread::sleep(Duration::from_millis(5));
        }

        child.wait_with_output().unwrap()
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn new_runtime_is_private_before_session_dispatch() {
    let runtime = Runtime::new();
    let output = runtime.invoke();
    assert!(String::from_utf8_lossy(&output.stderr).contains("usage: just session"));
    assert_eq!(
        fs::metadata(&runtime.path).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert!(runtime.path.join("control.lock").is_file());
}

#[test]
fn existing_private_runtime_retains_its_files() {
    let runtime = Runtime::new();
    fs::create_dir(&runtime.path).unwrap();
    fs::set_permissions(&runtime.path, fs::Permissions::from_mode(0o700)).unwrap();
    let state = runtime.path.join("process.json");
    fs::write(&state, "keep existing state").unwrap();
    let output = runtime.invoke();
    assert!(String::from_utf8_lossy(&output.stderr).contains("usage: just session"));
    assert_eq!(fs::read_to_string(state).unwrap(), "keep existing state");
    assert!(runtime.path.join("control.lock").is_file());
}

#[test]
fn permissive_runtime_is_rejected_without_session_file_mutation() {
    let runtime = Runtime::new();
    fs::create_dir(&runtime.path).unwrap();
    fs::set_permissions(&runtime.path, fs::Permissions::from_mode(0o777)).unwrap();
    let state = runtime.path.join("process.json");
    fs::write(&state, "keep existing state").unwrap();
    let output = runtime.invoke();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains(&format!("session runtime {}", runtime.path.display())),
        "{error}"
    );
    assert!(error.contains("0700"), "{error}");
    assert!(!runtime.path.join("control.lock").exists());
    assert_eq!(fs::read_to_string(state).unwrap(), "keep existing state");
    assert_eq!(
        fs::metadata(&runtime.path).unwrap().permissions().mode() & 0o777,
        0o777
    );
}

#[test]
fn symlinked_runtime_checks_and_reports_the_resolved_directory() {
    let runtime = Runtime::new();
    let target = runtime.root.join("shared-runtime");
    fs::create_dir(&target).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o777)).unwrap();
    std::os::unix::fs::symlink(&target, &runtime.path).unwrap();
    let output = runtime.invoke();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains(&format!("session runtime {}", target.display())),
        "{error}"
    );
    assert!(error.contains("0700"), "{error}");
    assert!(!target.join("control.lock").exists());
    assert_eq!(fs::read_link(runtime.path.clone()).unwrap(), target);
    assert_eq!(
        fs::metadata(&target).unwrap().permissions().mode() & 0o777,
        0o777
    );
}
