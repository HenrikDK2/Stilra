#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use super::*;
use files_transfer::trash::TrashLocation;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "stilra-undo-{tag}-{}-{}",
        std::process::id(),
        stilra_os_api::random::hex(6).unwrap()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn created_undo_refuses_replaced_or_nonempty_and_restores_raced_detach() {
    let dir = temp_dir("created");
    let path = dir.join("fresh.txt");
    let created = Created::new(&path).unwrap();

    // Non-empty file is refused without unlinking.
    fs::write(&path, b"typed").unwrap();
    assert!(created.apply(false).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"typed");

    // Post-detach mismatch restores staged file back to original path.
    let raced = dir.join("raced.txt");
    let created_raced = Created::new(&raced).unwrap();
    fs::write(&raced, b"concurrent").unwrap();
    let staged = stage_detach(&raced, &dir).unwrap();
    assert!(created_raced.finish_detached(&staged).is_err());
    assert!(!staged.exists());
    assert_eq!(fs::read(&raced).unwrap(), b"concurrent");

    // If original path is occupied during restore, error reports stranded staged path.
    let staged2 = stage_detach(&raced, &dir).unwrap();
    fs::write(&raced, b"occupant").unwrap();
    let err = created_raced.finish_detached(&staged2).unwrap_err();
    assert!(err.to_string().contains(&staged2.display().to_string()));
    assert!(staged2.exists());

    // Unchanged empty file with matching inode is unlinked cleanly.
    let untouched = dir.join("empty.txt");
    let created_ok = Created::new(&untouched).unwrap();
    created_ok.apply(false).unwrap();
    assert!(!untouched.exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copied_undo_refuses_replaced_and_verifies_trashed_inode() {
    let dir = temp_dir("copied");
    let path = dir.join("item.txt");
    fs::write(&path, b"original").unwrap();
    let copied = Copied::new(&path, &path).unwrap();

    let replacement = dir.join("replacement.txt");
    fs::write(&replacement, b"new").unwrap();
    fs::rename(&replacement, &path).unwrap();

    let cancel = AtomicBool::new(false);
    assert!(copied.apply(false, &cancel).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"new");

    // Post-trash mismatch restores the raced item via verify_trashed.
    let staged_trash = trash::put_at(
        &path,
        &cancel,
        trash::effective_uid().unwrap(),
        TrashLocation {
            root: dir.join("Trash"),
            original: path.clone(),
            home: true,
        },
        false,
        None,
    )
    .unwrap();
    let err = copied.verify_trashed(&staged_trash).unwrap_err();
    assert!(err.to_string().contains("replaced"));
    assert_eq!(fs::read(&path).unwrap(), b"new");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn history_replay_honors_cancellation() {
    let dir = temp_dir("cancel");
    let a = dir.join("a");
    let b = dir.join("b");
    fs::write(&b, b"data").unwrap();
    let mut history = History::default();
    history.record(vec![Change::Move(
        a,
        b.clone(),
        Entry::capture(&b).unwrap(),
    )]);

    let cancelled = AtomicBool::new(true);
    let err = history
        .replay(false, &cancelled, &mut Sharing::default())
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Interrupted);
    assert!(b.exists(), "cancelled undo must not move file");

    let _ = fs::remove_dir_all(&dir);
}
