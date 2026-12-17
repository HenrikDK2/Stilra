//! `Settings::spill` keeps one capture's window on disk without `STILRA_PROFILE=1`, loses nothing,
//! and frees the segments at stop. Own binary: environment-global.
#![expect(
    unsafe_code,
    reason = "Sets the process environment before any thread exists."
)]
use stilra_test::Sandbox;
use stilra_trace::profile::{self, Settings};

const EVENTS: u64 = 60_000;

fn status() -> String {
    let mut text = Vec::new();
    profile::write_session_status(&mut text).unwrap();

    String::from_utf8(text).unwrap()
}

#[test]
fn a_capture_spills_to_disk_and_frees_it_at_stop() {
    let sandbox = Sandbox::new("stilra-capture-spill");

    // SAFETY: the only test of this binary; nothing else reads the environment concurrently.
    unsafe {
        std::env::set_var("XDG_STATE_HOME", sandbox.path());
        std::env::remove_var("STILRA_PROFILE");
    }

    profile::start_with(Settings {
        spill: true,
        heap_sample_kib: Some(512),
        ..Settings::default()
    });

    for index in 0..EVENTS {
        stilra_trace::instant!("capture-event", [index, 0, 0, 0]);
    }

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);

    while status().contains("\"segments\":0,") {
        assert!(std::time::Instant::now() < deadline, "no segment written");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    assert_eq!(profile::lost_events(), 0);
    assert!(profile::started_ns() > 0);
    let whole = profile::snapshot()
        .samples()
        .iter()
        .filter(|sample| sample.name == "capture-event")
        .count();
    assert_eq!(whole as u64, EVENTS);

    // Stopping keeps only what never reached disk, and the segments go with the capture.
    let stopped = profile::stop();
    assert!(stopped.samples().len() < whole);
    assert!(status().contains("\"segments\":0,"), "{}", status());
}
