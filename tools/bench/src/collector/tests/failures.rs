use super::*;

#[test]
fn startup_timeout_cleans_inherited_and_detached_helpers_and_keeps_partial_data() {
    let fixture = Fixture::new("timeout", "failure");
    let start = Instant::now();
    let error = fixture
        .start(Duration::from_millis(300), false)
        .err()
        .unwrap();
    assert!(error.contains("profile start timed out"), "{error}");
    assert!(start.elapsed() < Duration::from_secs(3));
    fixture.stopped("worker.pid");
    fixture.stopped("helper.pid");
    fixture.stopped("detached.pid");
    fixture.retained();
}

#[test]
fn eof_and_nonzero_startup_do_not_wait_for_inherited_stdout() {
    for mode in ["eof0", "eof7"] {
        let fixture = Fixture::new(mode, "failure");
        let start = Instant::now();
        let error = fixture.start(Duration::from_secs(2), false).err().unwrap();
        assert!(error.contains("exited before readiness"), "{error}");
        assert!(start.elapsed() < Duration::from_secs(2));
        fixture.stopped("worker.pid");
        fixture.stopped("helper.pid");
        fixture.retained();
    }
}

#[test]
fn stop_timeout_and_nonzero_leave_reportable_data_and_retain_it_on_drop() {
    for (stop, expected) in [("timeout", "timed out"), ("failure", "stop failed")] {
        let fixture = Fixture::new("ready", stop);
        let mut collector = fixture.start(Duration::from_millis(300), false).unwrap();
        let start = Instant::now();
        let error = collector.stop().unwrap_err();
        assert!(error.contains(expected), "{error}");
        assert!(start.elapsed() < Duration::from_secs(3));
        assert!(collector.folder.join("samples.jsonl").is_file());
        fixture.stopped("worker.pid");
        fixture.stopped("stop.pid");
        drop(collector);
        fixture.retained();
    }
}

#[test]
fn invalid_ready_output_cannot_select_an_unrelated_capture_directory() {
    let fixture = Fixture::new("invalid", "failure");
    let error = fixture.start(Duration::from_secs(2), false).err().unwrap();
    assert!(error.contains("invalid capture directory"), "{error}");
    fixture.stopped("worker.pid");
    fixture.retained();
}

#[test]
fn report_failure_after_successful_stop_can_preserve_the_original_capture() {
    let fixture = Fixture::new("ready", "ready");
    let mut collector = fixture.start(Duration::from_secs(2), false).unwrap();
    collector.stop().unwrap();
    collector.preserve_failure("report copy failed").unwrap();
    fixture.retained();
    assert!(!collector.folder.exists());
}

#[test]
fn preservation_failure_is_returned_and_leaves_the_original_available() {
    let fixture = Fixture::new("ready", "ready");
    let mut collector = fixture.start(Duration::from_secs(2), false).unwrap();
    collector.stop().unwrap();
    fs::write(
        fixture
            .path()
            .join("out/hidden-workspace.collector-failure"),
        "blocked",
    )
    .unwrap();
    assert!(collector.preserve_failure("report copy failed").is_err());
    assert!(collector.folder.join("samples.jsonl").is_file());
}
