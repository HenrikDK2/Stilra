//! Verify process-global startup sink retries after both open and append failures.
use std::{fs, process::Command, sync::atomic::AtomicBool};
use stilra_trace::profile;

#[test]
fn failed_mark_is_retryable() {
    if let Some(path) = std::env::var_os("STILRA_TEST_MARK_PATH") {
        let seen = AtomicBool::new(false);
        profile::phase_tagged("init", 1);
        fs::remove_dir(&path).unwrap();
        std::os::unix::fs::symlink("/dev/full", &path).unwrap();
        profile::phase_once("first", &seen);
        profile::phase_tagged("init", 1);
        fs::remove_file(&path).unwrap();
        for _ in 0..2 {
            profile::phase_once("first", &seen);
            profile::phase_tagged("init", 1);
        }

        let marks = fs::read_to_string(path).unwrap();
        assert_eq!(marks.matches("first ").count(), 1);
        assert_eq!(marks.matches("init#1 ").count(), 1);
        return;
    }

    let dir = stilra_test::Sandbox::new("marks");
    let path = dir.create_dir("marks");
    let result = Command::new(std::env::current_exe().unwrap())
        .arg("--nocapture")
        .env("STILRA_TEST_MARK_PATH", &path)
        .env("STILRA_STARTUP_MARKS", &path)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{errors}");
    assert!(
        errors.contains("startup mark init") && errors.contains("startup mark first"),
        "{errors}"
    );
}
