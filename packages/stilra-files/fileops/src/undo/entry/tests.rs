#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::sharing::Sharing;
use stilra_os_files::file_tree::Stage;

#[test]
fn replacement_is_never_moved_even_after_redo() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".undo-").unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    fs::write(&b, b"old").unwrap();
    let change = Entry::capture(&b).unwrap();
    let cancel = AtomicBool::new(false);
    change.relocate(&b, &a, &cancel).unwrap();
    change.relocate(&a, &b, &cancel).unwrap();
    fs::remove_file(&b).unwrap();
    fs::write(&b, b"new").unwrap();
    assert!(change.relocate(&b, &a, &cancel).is_err());
    assert_eq!(fs::read(b).unwrap(), b"new");
    assert!(!a.exists());
}

#[test]
fn recreated_directory_restores_mode_and_refuses_a_replacement() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".undo-").unwrap();
    let path = dir.path().join("folder");
    fs::create_dir(&path).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o751)).unwrap();
    let entry = Entry::capture(&path).unwrap();
    entry.remove_directory(&path).unwrap();
    entry.create_directory(&path).unwrap();
    assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o751);
    fs::rename(&path, dir.path().join("saved")).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(entry.remove_directory(&path).is_err());
    assert!(path.exists());
}

#[test]
fn nonempty_directory_and_move_conflict_restore_original_names() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".undo-").unwrap();
    let path = dir.path().join("folder");
    fs::create_dir(&path).unwrap();
    let entry = Entry::capture(&path).unwrap();
    let child = path.join("data");
    fs::write(&child, b"keep").unwrap();
    assert!(entry.remove_directory(&path).is_err());
    let other = dir.path().join("conflict");
    fs::create_dir(&other).unwrap();
    assert!(
        entry
            .relocate(&path, &other, &AtomicBool::new(false))
            .is_err()
    );
    assert_eq!(fs::read(child).unwrap(), b"keep");
    assert!(other.is_dir());
}

#[test]
fn recreating_a_folder_refreshes_both_queued_renames() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".undo-").unwrap();
    let mut history = super::super::History::default();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    let c = dir.path().join("c");
    history.record(vec![Change::folder(&a).unwrap()]);
    for (from, to) in [(&a, &b), (&b, &c)] {
        fs::rename(from, to).unwrap();
        history.record(vec![Change::Move(
            from.clone(),
            to.clone(),
            Entry::capture(to).unwrap(),
        )]);
    }
    let cancel = AtomicBool::new(false);
    for _ in 0..3 {
        history
            .replay(false, &cancel, &mut Sharing::default())
            .unwrap();
    }
    assert!(!a.exists() && !b.exists() && !c.exists());
    for _ in 0..3 {
        history
            .replay(true, &cancel, &mut Sharing::default())
            .unwrap();
    }
    assert!(c.is_dir());
}
#[test]
fn recreate_file_and_replay_rename() {
    use super::super::{Created, History};
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".undo-").unwrap();
    let mut history = History::default();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    history.record(vec![Change::File(Created::new(&a).unwrap())]);
    fs::rename(&a, &b).unwrap();
    history.record(vec![Change::Move(
        a,
        b.clone(),
        Entry::capture(&b).unwrap(),
    )]);
    let cancel = AtomicBool::new(false);
    history
        .replay(false, &cancel, &mut Sharing::default())
        .unwrap();
    history
        .replay(false, &cancel, &mut Sharing::default())
        .unwrap();
    fs::write(dir.path().join("unrelated"), b"x").unwrap();
    history
        .replay(true, &cancel, &mut Sharing::default())
        .unwrap();
    history
        .replay(true, &cancel, &mut Sharing::default())
        .unwrap();
    assert!(b.is_file());
}
#[test]
fn copied_move_then_undo_previous_rename() {
    use super::super::History;
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".undo-").unwrap();
    let mut history = History::default();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    let c = dir.path().join("c");
    fs::write(&a, b"old").unwrap();
    fs::rename(&a, &b).unwrap();
    history.record(vec![Change::Move(
        a.clone(),
        b.clone(),
        Entry::capture(&b).unwrap(),
    )]);
    let cancel = AtomicBool::new(false);
    let meta = direct::move_copy(&b, &c, &cancel, &|_| {}).unwrap();
    history.record(vec![Change::Move(b, c.clone(), Entry::from_moved(meta))]);
    history
        .replay(false, &cancel, &mut Sharing::default())
        .unwrap();
    history
        .replay(false, &cancel, &mut Sharing::default())
        .unwrap();
    assert!(a.is_file());
    for _ in 0..2 {
        history
            .replay(true, &cancel, &mut Sharing::default())
            .unwrap();
    }
    assert!(c.is_file());
}
#[test]
fn copied_move_of_different_hard_link_keeps_prior_rename() {
    use super::super::History;
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".undo-").unwrap();
    let mut history = History::default();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    let c = dir.path().join("c");
    let d = dir.path().join("d");
    fs::write(&a, b"old").unwrap();
    fs::hard_link(&a, &c).unwrap();
    fs::rename(&a, &b).unwrap();
    history.record(vec![Change::Move(
        a.clone(),
        b.clone(),
        Entry::capture(&b).unwrap(),
    )]);
    let cancel = AtomicBool::new(false);
    let moved = direct::move_copy(&c, &d, &cancel, &|_| {}).unwrap();
    history.record(vec![Change::Move(c, d, Entry::from_moved(moved))]);
    history
        .replay(false, &cancel, &mut Sharing::default())
        .unwrap();
    history
        .replay(false, &cancel, &mut Sharing::default())
        .unwrap();
    assert!(a.is_file());
}
#[test]
fn copied_move_under_renamed_parent() {
    use super::super::History;
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".undo-").unwrap();
    let mut history = History::default();
    let first = dir.path().join("first");
    let last = dir.path().join("last");
    fs::create_dir(&first).unwrap();
    let a = first.join("a");
    let b = first.join("b");
    let c = dir.path().join("c");
    let d = dir.path().join("d");
    fs::write(&a, b"old").unwrap();
    fs::hard_link(&a, &c).unwrap();
    fs::rename(&a, &b).unwrap();
    history.record(vec![Change::Move(
        a.clone(),
        b.clone(),
        Entry::capture(&b).unwrap(),
    )]);
    fs::rename(&first, &last).unwrap();
    history.record(vec![Change::Move(
        first,
        last.clone(),
        Entry::capture(&last).unwrap(),
    )]);
    let cancel = AtomicBool::new(false);
    let moved = direct::move_copy(&last.join("b"), &d, &cancel, &|_| {}).unwrap();
    history.record(vec![Change::Move(
        last.join("b"),
        d,
        Entry::from_moved(moved),
    )]);
    history
        .replay(false, &cancel, &mut Sharing::default())
        .unwrap();
    history
        .replay(false, &cancel, &mut Sharing::default())
        .unwrap();
    history
        .replay(false, &cancel, &mut Sharing::default())
        .unwrap();
    assert!(a.is_file());
}
