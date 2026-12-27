use super::*;
#[test]
fn flush_bounded_behind_stderr_lock() {
    const MODE: &str = "STILRA_TEST_STALLED_LOG";
    if std::env::var_os(MODE).is_some() {
        let lock = io::stderr().lock();
        let _guard = init_session("stall");
        flush();
        assert!(
            LOGGER
                .get()
                .unwrap()
                .dropped
                .load(std::sync::atomic::Ordering::Relaxed)
                > 0
        );
        drop(lock);
        flush();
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
