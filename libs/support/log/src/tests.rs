#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

#[test]
fn flush_bounded_behind_stderr_lock() {
    const MODE: &str = "STILRA_TEST_STALLED_LOG";
    if std::env::var_os(MODE).is_some() {
        let lock = std::io::stderr().lock();
        let _guard = init_session("stall");
        flush();
        assert!(dropped_count() > 0);
        drop(lock);
        flush();
        assert!(dropped_count() > 0);
        return;
    }

    let dir = std::env::temp_dir().join(format!("log-stall-{}", std::process::id()));
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::flush_bounded_behind_stderr_lock",
            "--nocapture",
        ])
        .env(MODE, "1")
        .env("STILRA_LOG_DIR", &dir)
        .env("STILRA_LOG", "info")
        .spawn()
        .unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(6);

    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success());
            break;
        }

        if std::time::Instant::now() > end {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("flush hung");
        }

        std::thread::park_timeout(std::time::Duration::from_millis(10));
    }

    assert!(
        std::fs::read_to_string(dir.join("stall.log"))
            .unwrap()
            .contains("dropped=1")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn error_storm_is_suppressed_and_flight_tail_dumps_rate_limited_and_on_fatal() {
    const MODE: &str = "STILRA_TEST_STORM_AND_FLIGHT";
    if std::env::var_os(MODE).is_some() {
        let _guard = init_session("storm");
        flight::record("kms", "page_flip", 77, 16, "pre-error");

        for _ in 0..1000 {
            error!("kms", "flip failed");
        }

        error!("kms", "secondary error");
        assert_eq!(dropped_count(), 0);
        fatal("unrecoverable kms fault");
        return;
    }

    let dir = std::env::temp_dir().join(format!("log-storm-{}", std::process::id()));
    let _ok = std::fs::remove_dir_all(&dir).is_ok();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::error_storm_is_suppressed_and_flight_tail_dumps_rate_limited_and_on_fatal",
            "--nocapture",
        ])
        .env(MODE, "1")
        .env("STILRA_LOG_DIR", &dir)
        .env("STILRA_LOG", "info")
        .status()
        .unwrap();
    assert!(status.success());

    let log_text = std::fs::read_to_string(dir.join("storm.log")).unwrap();
    assert_eq!(log_text.matches("msg=flip failed").count(), 1, "{log_text}");
    assert!(log_text.contains("suppressed=999"), "{log_text}");
    assert_eq!(
        log_text.matches("category=flight ").count(),
        1,
        "flight tail on Error must be rate-limited: {log_text}"
    );
    assert!(log_text.contains("op=page_flip id=77"), "{log_text}");

    let crash_file = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("crash-storm-")
        })
        .expect("crash report written by fatal()");
    let crash_text = std::fs::read_to_string(crash_file.path()).unwrap();
    assert!(crash_text.contains("Flight recorder:"), "{crash_text}");
    assert!(
        crash_text.contains("category=kms op=page_flip id=77 value=16 detail=pre-error"),
        "{crash_text}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}
