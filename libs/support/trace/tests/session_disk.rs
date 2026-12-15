//! `STILRA_PROFILE=1`: lanes drain to compressed segments on disk, the dump merges disk and RAM,
//! and the disk cap prunes the oldest segments with a marker. Own binary: environment-global.
#![expect(
    unsafe_code,
    reason = "Sets the process environment before any thread exists."
)]
use stilra_trace::profile;

const EVENTS: u64 = 60_000;

fn status() -> String {
    let mut text = Vec::new();
    profile::write_session_status(&mut text).unwrap();

    String::from_utf8(text).unwrap()
}

#[test]
fn session_segments_grow_prune_and_merge_into_the_dump() {
    let root = std::env::temp_dir().join(format!("stilra-session-test-{}", std::process::id()));

    // SAFETY: the only test of this binary; nothing else reads the environment concurrently.
    unsafe {
        std::env::set_var("XDG_STATE_HOME", &root);
        std::env::set_var("STILRA_PROFILE", "1");
    }

    profile::set_session_max_bytes(16 << 20);
    profile::start();

    for index in 0..EVENTS {
        stilra_trace::instant!("session-event", [index, 0, 0, 0]);
    }

    let first = status();
    assert!(first.contains("\"enabled\":true"), "{first}");

    // The writer is event driven: wait until it has drained what was queued.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);

    let directory = first
        .split("\"dir\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap();
    while status().contains("\"segments\":0,") {
        assert!(
            std::time::Instant::now() < deadline,
            "no segment written: {first}"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    let events = |snapshot: &profile::Snapshot| {
        snapshot
            .samples()
            .iter()
            .filter(|s| s.name == "session-event")
            .map(|s| (s.timestamp_ns, s.args[0]))
            .collect::<Vec<_>>()
    };
    let full = events(&profile::snapshot());
    assert!(full.iter().map(|(_, id)| *id).eq(0..EVENTS));

    // A cutoff inside the first segment must preserve every later event in order.
    let cutoff = full[100].0;
    let suffix = &full[full.partition_point(|(time, _)| *time < cutoff)..];
    assert_eq!(events(&profile::snapshot_since(cutoff)), suffix);

    // A file can disappear after the writer's metadata was copied. The dump
    // should still contain the intact tail without placeholder records.
    let oldest = std::fs::read_dir(directory)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "seg"))
        .min()
        .unwrap();
    let hidden = root.join("hidden.seg");
    std::fs::rename(&oldest, &hidden).unwrap();
    let tail = events(&profile::snapshot());
    std::fs::rename(hidden, oldest).unwrap();
    assert!(!tail.is_empty() && tail.len() < full.len());
    assert!(full.ends_with(&tail));

    let target = root.join("dump");
    std::fs::create_dir_all(&target).unwrap();
    let linked = profile::link_session_segments(&target).unwrap();
    assert!(linked > 0 && target.join("session-segments/index.json").exists());

    // Past the cap the oldest segments go and a marker says so.
    profile::set_session_max_bytes(1 << 20);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);

    let pruned = loop {
        let text = status();

        if !text.contains("\"pruned_segments\":0,") || std::time::Instant::now() > deadline {
            break text;
        }

        // Pace bursts until the disk cap is hit. A single large burst
        // can overflow the writer queue before enough bytes reach disk.
        for index in 0..32_000 {
            stilra_trace::instant!("session-more", [index, 0, 0, 0]);
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };

    assert!(!pruned.contains("\"pruned_segments\":0,"), "{pruned}");
    let _ = std::fs::remove_dir_all(root);
}
