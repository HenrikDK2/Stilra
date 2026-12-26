use super::*;
#[test]
fn missing_segment_and_duplicate_payloads() {
    let stage = scratch("payload");
    let root = stage.path();
    five_segments(root);
    let dir = root.join(DIRECTORY);
    fs::remove_file(dir.join("seg-00000001.seg")).unwrap();
    let first = sample(0, 2000, NO_DURATION, 1);
    let mut second = first;
    second.args[1] = 7;
    fs::write(
        dir.join("seg-00000002.seg"),
        encode(&["memory:x"], &[first, second, first]),
    )
    .unwrap();

    let mut recording = Recording::new(root);
    recording.count_trace(&[test_event("memory:x", &first, 1)], Some(6000));
    let rows: Vec<_> = recording.events(1).collect();
    assert_eq!(recording.skipped, 1);
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0]["args"]["id"].i(), 7);
    assert_eq!(rows[1]["args"]["id"].i(), 2);
}
#[test]
fn failed_replay_is_not_analysed() {
    let stage = scratch("replay");
    five_segments(stage.path());
    let mut recording = Recording::new(stage.path());
    recording.count_trace(&[], None);
    let events = recording.events(1);
    fs::remove_file(stage.path().join(DIRECTORY).join("seg-00000003.seg")).unwrap();
    assert_eq!(events.count(), 4);
    assert_eq!((recording.analysed, recording.skipped), (4, 1));
    assert_eq!(recording.events_from_ns(), 3000);
}

#[test]
fn symlink_segment_is_unreadable() {
    let stage = scratch("link");
    five_segments(stage.path());
    let dir = stage.path().join(DIRECTORY);
    let path = dir.join("seg-00000001.seg");
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(dir.join("seg-00000002.seg"), path).unwrap();
    let mut recording = Recording::new(stage.path());
    recording.count_trace(&[], None);
    assert_eq!(recording.events(1).count(), 4);
    assert_eq!(recording.skipped, 1);
}
