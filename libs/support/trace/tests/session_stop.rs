//! `STILRA_PROFILE=1`: a stopped recording leaves its written events on disk instead of holding
//! all of them in memory, and a dump still finds them. Own binary: environment-global.
use std::path::Path;
use stilra_sys::process_env;
use stilra_test::Sandbox;
use stilra_trace::profile::{self, Snapshot};

const EVENTS: u64 = 60_000;

fn ids(snapshot: &Snapshot) -> Vec<u64> {
    snapshot
        .samples()
        .iter()
        .filter(|sample| sample.name == "session-event")
        .map(|sample| sample.args[0])
        .collect()
}

fn status() -> String {
    let mut text = Vec::new();
    profile::write_session_status(&mut text).unwrap();

    String::from_utf8(text).unwrap()
}

fn status_number(name: &str) -> u64 {
    let text = status();
    let value = text.split(&format!("\"{name}\":")).nth(1).unwrap();

    value
        .split([',', '}'])
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

#[test]
fn a_stopped_session_reads_its_segments_only_when_asked() {
    let sandbox = Sandbox::new("stilra-session-stop");

    // The only test of this binary: nothing else reads the environment concurrently.
    process_env::set_for_test("XDG_STATE_HOME", sandbox.path());
    process_env::set_for_test("STILRA_PROFILE", "1");
    profile::start();

    for index in 0..EVENTS {
        stilra_trace::instant!("session-event", [index, 0, 0, 0]);
    }

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);

    while status().contains("\"segments\":0,") {
        assert!(std::time::Instant::now() < deadline, "no segment written");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    let stopped = profile::stop();
    assert!(ids(&stopped).into_iter().eq(0..EVENTS));

    // The writer counts a block as queued until its segment is listed, so under one flush it is
    // idle, and nothing queues after the stop. Hiding the directory earlier would fail its write.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);

    while status_number("queued_bytes") >= status_number("ram_flush_bytes") {
        assert!(std::time::Instant::now() < deadline, "the writer is busy");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    assert_eq!(status_number("dropped_samples"), 0);

    // `stop` followed by a dump.
    let dumped = profile::snapshot_deferred().finish();
    assert!(ids(&dumped).into_iter().eq(0..EVENTS));
    assert_eq!(ids(&profile::snapshot()), ids(&stopped));
    assert_eq!(ids(&profile::stop()), ids(&stopped));

    let cutoff = stopped.samples()[100].timestamp_ns;
    let first = stopped
        .samples()
        .partition_point(|sample| sample.timestamp_ns < cutoff);
    assert_eq!(
        ids(&profile::snapshot_since(cutoff)),
        ids(&stopped)[first..]
    );

    // Without the files only what never reached them is left.
    let text = status();
    let directory = text.split("\"dir\":\"").nth(1).unwrap();
    let directory = Path::new(directory.split('"').next().unwrap());
    let hidden = sandbox.join("hidden");
    std::fs::rename(directory, &hidden).unwrap();
    assert!(ids(&profile::snapshot()).len() < stopped.samples().len() / 2);
    std::fs::rename(hidden, directory).unwrap();
    assert_eq!(ids(&profile::snapshot()), ids(&stopped));
}
