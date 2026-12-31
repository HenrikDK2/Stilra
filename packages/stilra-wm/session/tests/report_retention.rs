//! Log retention of the issue report.

use std::fs;
use std::time::{Duration, UNIX_EPOCH};
use wm_session::report::logs;

/// An 8-day-old log is removed and a 6-day-old one kept, against a frozen clock.
#[test]
fn logs_older_than_seven_days_are_removed() {
    let stage =
        std::env::temp_dir().join(format!("stilra-report-retention-{}", std::process::id()));
    let logs = stage.join("logs");
    fs::create_dir_all(logs.join("apps")).expect("log folders");
    let now = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let aged = |name: &str, days: u64| {
        let path = logs.join(name);
        fs::write(&path, "x").expect("log file");
        fs::File::options()
            .write(true)
            .open(&path)
            .expect("log file opens")
            .set_modified(now - Duration::from_secs(days * 86400))
            .expect("modification time");
    };

    aged("wm.log.1", 8);
    aged("apps/old.log", 8);
    aged("wm.log", 6);
    aged("crash-wm-1-2.log", 6);
    aged("notes.txt", 30);

    assert_eq!(logs::prune(&logs, now), 2);
    assert!(!logs.join("wm.log.1").exists() && !logs.join("apps/old.log").exists());
    assert!(logs.join("wm.log").exists() && logs.join("crash-wm-1-2.log").exists());
    assert!(logs.join("notes.txt").exists(), "only logs are pruned");
    fs::remove_dir_all(stage).expect("cleanup");
}
