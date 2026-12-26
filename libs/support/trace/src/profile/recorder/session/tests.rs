use super::*;
use std::io;

#[test]
fn failed_write_counts_the_whole_batch() {
    let root = stilra_test::Sandbox::new("write-failure");
    let mut state = State::default();
    let error = write_atomic(root.path(), b"data").unwrap_err();
    failed(&mut state, 2, 17, &error);
    assert_eq!((state.dropped_blocks, state.dropped_samples), (2, 17));
}

#[test]
fn prune_retries_marker_but_never_counts_failed_removal() {
    let root = stilra_test::Sandbox::new("pruning");
    let mut state = State {
        dir: root.path().into(),
        disk_bytes: 4,
        ..State::default()
    };
    for i in 0..2 {
        let path = root.join(format!("{i}.seg"));
        fs::create_dir(&path).unwrap();
        state.segments.push(Segment {
            path,
            bytes: 2,
            first_ns: 1,
            last_ns: 2,
            samples: 1,
        });
    }

    assert!(prune(&mut state, 2).is_err());
    assert_eq!((state.disk_bytes, state.segments.len()), (4, 2));
    fs::remove_dir(root.join("0.seg")).unwrap();
    fs::write(root.join("0.seg"), "xx").unwrap();
    let marker = root.create_dir("pruned.json");
    assert!(prune(&mut state, 2).is_err());
    assert_eq!((state.disk_bytes, state.pruned_segments), (2, 1));
    fs::remove_dir(&marker).unwrap();
    prune(&mut state, 2).unwrap();
    assert!(
        fs::read_to_string(marker)
            .unwrap()
            .contains("\"pruned_segments\":1")
    );
}

#[test]
fn stale_cleanup_only_removes_canonical_dead_sessions() {
    let root = stilra_test::Sandbox::new("stale");
    let live = format!("session-1234abcd-{}", std::process::id());
    let names = [
        "session-1234abcd-4294967295",
        "session-other-data-4294967295",
        "session-xx-4294967295",
        "session-1234abcd-0002",
        &live,
    ];
    for name in names {
        let path = root.create_dir(name);
        fs::File::open(path)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
    }

    remove_stale(root.path()).unwrap();
    for (i, name) in names.into_iter().enumerate() {
        assert_eq!(root.join(name).try_exists().unwrap(), i != 0);
    }

    assert_eq!(
        remove_stale(&root.join("missing")).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
}
