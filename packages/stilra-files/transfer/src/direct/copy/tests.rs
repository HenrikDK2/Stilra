#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

#[test]
fn rollback_stops_before_moving_ancestors_of_retained_data() {
    let stage =
        file_tree::Stage::with_prefix(&std::env::temp_dir(), ".rollback-claim-remember-").unwrap();
    let root = stage.path().join("copy");
    fs::create_dir(&root).unwrap();
    let retained = root.join("retained");
    let replaced = root.join("replaced");
    let moved = root.join("moved");
    fs::write(&retained, b"partial copy").unwrap();
    fs::write(&replaced, b"selected").unwrap();
    let cancel = AtomicBool::new(false);
    let advance = |_| {};
    let mut tree = CopyTree {
        cancel: &cancel,
        advance: &advance,
        created: Vec::new(),
        copies: Vec::new(),
        policy: Policy::direct(),
    };
    for path in [&root, &retained, &replaced] {
        tree.remember(path, &path.symlink_metadata().unwrap());
    }
    fs::rename(&replaced, &moved).unwrap();
    fs::write(&replaced, b"different entry").unwrap();

    let error = tree.rollback(io::Error::other("Copy stopped"));

    assert!(error.get_ref().unwrap().is::<IncompleteRollback>());
    assert!(error.to_string().contains("partial copy cleanup failed"));
    assert!(error.to_string().contains("remaining partial data"));
    assert_eq!(fs::read(&retained).unwrap(), b"partial copy");
    assert_eq!(fs::read(&replaced).unwrap(), b"different entry");
    assert_eq!(fs::read(&moved).unwrap(), b"selected");
}
