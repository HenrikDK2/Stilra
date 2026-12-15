use super::*;
use crate::common::json::Json;

#[test]
fn timeout_observes_owned_processes_before_their_existing_cleanup() {
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "collector::tests::diagnostics::timeout_fixture",
            "--nocapture",
        ])
        .env("COLLECTOR_DIAGNOSTIC_FIXTURE", "1")
        .env("COLLECTOR_PRIVATE_MARKER", "private-marker")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let pids: Vec<f64> = stdout
        .lines()
        .find_map(|line| line.strip_prefix("collector-pids "))
        .unwrap()
        .split_whitespace()
        .map(|pid| pid.parse().unwrap())
        .collect();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!stderr.contains("private-marker"));
    let rows: Vec<_> = stderr
        .lines()
        .filter_map(|line| line.strip_prefix("profile-owned "))
        .map(|row| Json::parse(row).unwrap())
        .collect();
    let inventory = rows
        .iter()
        .find(|row| row.get("event").as_str() == Some("inventory"))
        .unwrap();
    assert_eq!(inventory.get("inventory_complete").as_bool(), Some(true));
    assert_eq!(inventory.get("row_limit").as_f64(), Some(32.0));
    assert!(rows.len() <= 33);
    for pid in pids {
        let row = rows
            .iter()
            .find(|row| row.get("pid").as_f64() == Some(pid))
            .unwrap();
        assert_eq!(row.get("schema_version").as_f64(), Some(1.0));
        assert_eq!(row.get("event").as_str(), Some("process"));
        assert!(row.get("rss_pages").as_f64().unwrap() > 0.0);
        for (name, value) in row.fields() {
            if name != "event" {
                assert!(value.as_f64().is_some(), "{name}");
            }
        }
    }
}

#[test]
fn timeout_fixture() {
    if std::env::var_os("COLLECTOR_DIAGNOSTIC_FIXTURE").is_none() {
        return;
    }
    let fixture = Fixture::new("ready", "timeout");
    let mut collector = fixture.start(Duration::from_millis(300), true).unwrap();
    let error = collector.stop().unwrap_err();
    assert!(error.contains("profile stop timed out"));
    let worker = fs::read_to_string(fixture.path().join("worker.pid")).unwrap();
    let stop = fs::read_to_string(fixture.path().join("stop.pid")).unwrap();
    println!("collector-pids {} {}", worker.trim(), stop.trim());
    fixture.stopped("worker.pid");
    fixture.stopped("stop.pid");
    drop(collector);
    fixture.retained();
}
