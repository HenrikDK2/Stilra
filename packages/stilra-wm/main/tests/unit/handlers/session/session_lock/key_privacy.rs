use wm_input_ops::keys::KeyEntryState as _;
#[stilra_unit::test]
fn key_recordings_are_opaque_even_while_locked() {
    use stilra_trace::profile;
    use wm_session::report;

    let sandbox = stilra_test::Sandbox::new("key-privacy");
    let path = sandbox.join("trace");
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.trace = wm_trace_model::Trace::new(Some(path.clone()), 128).unwrap();
    let _profiler = stilra_test::profiler_lock();
    profile::start();
    for locked in [false, true] {
        state.session.lock.set_locked(locked);
        for down in [true, false] {
            state.key(101, 48, down);
        }
    }
    let segment = profile::snapshot_since(0);
    let recording = profile::stop();
    state.trace.write().unwrap();
    let trace = std::fs::read_to_string(path).unwrap();
    let ids: Vec<_> = trace
        .lines()
        .filter_map(|line| line.split_once(" key_in "))
        .map(|(_, arg)| arg.split_once(':').unwrap().0.parse::<u64>().unwrap())
        .collect();
    assert_eq!(ids.len(), 4);
    assert!(ids.iter().all(|id| *id > u64::from(u32::MAX)));
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
    let folder = sandbox.create_dir("recording");
    for (name, snapshot) in [
        ("segment.trace.json", segment),
        ("wm.trace.json", recording),
    ] {
        let spans: Vec<_> = snapshot
            .samples()
            .iter()
            .filter(|s| s.name == "key-dispatch" && s.args[0] == 101)
            .map(|s| s.args[1])
            .collect();
        assert_eq!(spans, ids);
        snapshot
            .write_chrome(std::fs::File::create(folder.join(name)).unwrap())
            .unwrap();
    }
    let archive = report::write(&report::Request {
        kind: report::Kind::Profile,
        home: sandbox.path(),
        logs: &sandbox.join("logs"),
        config: &sandbox.join("config"),
        now: std::time::UNIX_EPOCH,
        stamp: "synthetic",
        live: "",
        recording: Some(&folder),
    })
    .unwrap();
    let bytes = std::fs::read(archive).unwrap();
    let zip: String = report::read_test_archive(&bytes)
        .into_iter()
        .map(|(_, body)| String::from_utf8_lossy(&body).into_owned())
        .collect();
    assert_eq!(zip.matches(r#""key-dispatch""#).count(), 8);
    assert!(!zip.contains(r#""arg0":101,"arg1":48,"#));
}

#[stilra_unit::test]
fn rolling_recorder_keeps_only_opaque_key_correlators() {
    use std::{env, fs, os::fd::AsFd, process::Command};
    use stilra_trace::profile;

    // The rolling recorder is process-wide. Only enable it in a fresh test
    // process with its own state root, never the developer's session store.
    if env::var_os("ISOLATED_KEY_RECORDING").is_none() {
        let sandbox = stilra_test::Sandbox::new("rolling-key-privacy");
        let status = Command::new(env::current_exe().unwrap())
            .env_clear()
            .env("HOME", sandbox.path())
            .env("XDG_STATE_HOME", sandbox.path())
            .env("XDG_RUNTIME_DIR", sandbox.path())
            .env("STILRA_PROFILE", "1")
            .env("ISOLATED_KEY_RECORDING", "1")
            .arg("rolling_recorder_keeps_only_opaque_key_correlators")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    profile::start();
    for locked in [false, true] {
        state.session.lock.set_locked(locked);
        state.key(101, 48, true);
        state.key(101, 48, false);
    }
    let root = std::path::PathBuf::from(env::var_os("XDG_STATE_HOME").unwrap());
    let session = fs::read_dir(root.join("stilra/profiles"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    // Seal the lane holding the four keyboard spans. Wait for a second
    // publication so the first block is also committed to the writer's index.
    for sequence in 1..=2 {
        let path = session.join(format!("seg-{sequence:08}.seg"));
        let mut watch = stilra_sys::inotify::Watch::new(&path).unwrap();
        for index in 0..60_000 {
            stilra_trace::instant!("synthetic-fill", [index, 0, 0, 0]);
        }
        while !path.exists() {
            stilra_test::wait_readable(watch.as_fd());
            watch.changed().unwrap();
        }
    }
    let dump = root.join("dump");
    assert!(profile::link_session_segments(&dump).unwrap() > 0);
    let bytes = fs::read(dump.join("session-segments/seg-00000001.seg")).unwrap();
    let data = stilra_sys_net::zstd::decompress(&bytes).unwrap_or(bytes);
    assert!(data.starts_with(b"SPS1"));
    let recording = profile::stop();
    let ids: Vec<_> = recording
        .samples()
        .iter()
        .filter(|s| s.name == "key-dispatch")
        .map(|s| s.args[1])
        .collect();
    assert_eq!(ids.len(), 4);
    let contains = |id: u64| {
        let fields = [101u64.to_le_bytes(), id.to_le_bytes()].concat();
        data.windows(fields.len()).any(|window| window == fields)
    };
    assert!(!contains(48));
    assert!(
        ids.iter()
            .all(|&id| id > u64::from(u32::MAX) && contains(id))
    );
}
