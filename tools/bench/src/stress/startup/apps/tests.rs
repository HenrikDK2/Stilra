use super::*;

#[test]
fn a_failed_startup_measurement_reaps_the_client() {
    let scratch = stilra_tool_common::testing::TempDir::new("bench-failed-launch");
    let executable = std::env::current_exe().unwrap();
    let wm = executable
        .ancestors()
        .skip(1)
        .map(|dir| dir.join("bench-fixture-session-wm"))
        .find(|path| path.is_file())
        .expect("fixture compositor binary");
    let mut session = Session::start_with(
        scratch.path(),
        &wm,
        &[],
        &[("STILRA_BENCH_TEST_WM_MODE", Some("ready"))],
        None,
    )
    .unwrap();
    let client = session
        .spawn(Path::new("sh"), &["-c", "exec sleep 30"], &[], QUIET)
        .unwrap();
    let pid = client.pid;
    drop(client);

    let result = finish_client(&mut session, pid, "test", |session| {
        assert!(session.client_alive(pid).unwrap());
        Err("injected observation failure".into())
    });
    assert_eq!(
        result.err().as_deref(),
        Some("injected observation failure")
    );
    assert!(session.client_alive(pid).unwrap_err().contains("not owned"));
}

#[test]
fn startup_clock_boundaries_are_validated_without_replacing_unknown_cpu() {
    assert_eq!(applied_ms(1_000_000, 2_000_000, 3_000_000), Ok(1.0));
    assert!(applied_ms(2, 1, 3).is_err());
    assert!(applied_ms(1, 3, 2).is_err());
    assert_eq!(observation_delay(1_000_000, 2_000_000, Some(0)), Some(1.0));
    assert_eq!(observation_delay(1_000_000, 2_000_000, None), None);
}
