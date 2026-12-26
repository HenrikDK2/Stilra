//! `STILRA_PROFILE=1`: lanes drain to compressed segments on disk, the dump merges disk and RAM,
//! and the disk cap prunes the oldest segments with a marker. Own binary: environment-global.
#![expect(
    unsafe_code,
    reason = "Sets the process environment before any thread exists."
)]
use std::path::Path;
use stilra_test::Sandbox;
use stilra_trace::profile;

const EVENTS: u64 = 60_000;

fn status() -> String {
    let mut text = Vec::new();
    profile::write_session_status(&mut text).unwrap();

    String::from_utf8(text).unwrap()
}

/// The number after `"key":` in a flat JSON text.
fn number(text: &str, key: &str) -> u64 {
    let (_, rest) = text.split_once(&format!("\"{key}\":")).unwrap();
    let digits = rest.split(|c: char| !c.is_ascii_digit()).next().unwrap();

    digits.parse().unwrap()
}

/// Wait until the writer has nothing left to do, so no segment appears or goes away.
fn settle() {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);

    loop {
        let text = status();

        if number(&text, "queued_bytes") < number(&text, "ram_flush_bytes") {
            break;
        }

        assert!(std::time::Instant::now() < deadline, "writer busy: {text}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Dump into `target` and check every file it names against the recording's marker.
fn assert_whole_dump(target: &Path, marker: &str) {
    assert!(profile::link_session_segments(target).unwrap() > 0);
    let folder = target.join("session-segments");
    let index = std::fs::read_to_string(folder.join("index.json")).unwrap();

    for entry in index.split("{\"file\":\"").skip(1) {
        let name = entry.split('"').next().unwrap();
        let length = std::fs::metadata(folder.join(name)).unwrap().len();
        assert_eq!(length, number(entry, "bytes"), "{name}");
    }

    let copied = std::fs::read_to_string(folder.join("pruned.json")).unwrap();
    assert_eq!(copied, marker);

    for entry in std::fs::read_dir(&folder).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(!name.ends_with(".partial"), "{name}");
    }
}

#[test]
fn session_segments_grow_prune_and_merge_into_the_dump() {
    let sandbox = Sandbox::new("stilra-session-test");

    // SAFETY: the only test of this binary; nothing else reads the environment concurrently.
    unsafe {
        std::env::set_var("XDG_STATE_HOME", sandbox.path());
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
    let hidden = sandbox.join("hidden.seg");
    std::fs::rename(&oldest, &hidden).unwrap();
    let incomplete = profile::snapshot();
    let tail = events(&incomplete);
    assert_eq!(incomplete.dropped(), full.len() - tail.len());
    let failed = sandbox.create_dir("failed");
    assert!(profile::link_session_segments(&failed).is_err());
    assert!(!failed.join("session-segments/index.json").exists());
    std::fs::rename(hidden, oldest).unwrap();
    assert!(!tail.is_empty() && tail.len() < full.len());
    assert!(full.ends_with(&tail));

    let target = sandbox.join("dump");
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

    // Dumping again, or into the recording itself, must not empty the recorded files.
    settle();
    let marker = std::fs::read_to_string(Path::new(directory).join("pruned.json")).unwrap();
    let repeated = sandbox.join("repeated");
    std::fs::create_dir(&repeated).unwrap();
    assert_whole_dump(&repeated, &marker);
    assert_whole_dump(&repeated, &marker);

    let own = sandbox.join("own");
    std::fs::create_dir(&own).unwrap();
    std::os::unix::fs::symlink(directory, own.join("session-segments")).unwrap();
    assert_whole_dump(&own, &marker);
    assert_whole_dump(&repeated, &marker);

    check_write_failure_and_restart(&sandbox, directory);
}

fn check_write_failure_and_restart(sandbox: &Sandbox, directory: &str) {
    let before = number(&status(), "dropped_samples");
    let saved = sandbox.join("saved");
    std::fs::rename(directory, &saved).unwrap();
    std::fs::write(directory, "writer must fail").unwrap();
    for index in 0..EVENTS {
        stilra_trace::instant!("write-failure", [index, 0, 0, 0]);
    }

    settle();
    let failed = status();
    assert!(number(&failed, "dropped_samples") > before, "{failed}");
    std::fs::remove_file(directory).unwrap();
    std::fs::rename(saved, directory).unwrap();
    assert!(profile::snapshot().dropped() >= number(&failed, "dropped_samples") as usize);

    let pending = profile::snapshot_deferred();
    let retained = profile::snapshot();
    profile::start();
    let prior = pending.finish();
    assert_eq!(
        prior.samples().len() + prior.dropped(),
        retained.samples().len() + retained.dropped()
    );
}
