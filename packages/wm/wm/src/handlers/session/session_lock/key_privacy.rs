#[test]
fn key_recordings_are_opaque_even_while_locked() {
    use stilra_trace::profile;

    let sandbox = stilra_test::Sandbox::new("key-privacy");
    let path = sandbox.join("trace");
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.trace = crate::trace::Trace::new(Some(path.clone()), 128).unwrap();
    profile::start();
    for locked in [false, true] {
        state.session_lock.locked = locked;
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
    use wm_session::report;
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
    let zip = String::from_utf8_lossy(&bytes);
    assert_eq!(zip.matches(r#""key-dispatch""#).count(), 8);
    assert!(!zip.contains(r#""arg0":101,"arg1":48,"#));
}
