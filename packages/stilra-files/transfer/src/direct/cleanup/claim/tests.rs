#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};
use stilra_os_files::file_tree::{Stage, entry_exists};

fn fixture() -> Stage {
    Stage::with_prefix(&std::env::temp_dir(), ".cleanup-claim-test-").unwrap()
}

#[test]
fn claimed_files_links_and_empty_directories_are_removed() {
    for kind in ["file", "link", "directory"] {
        let stage = fixture();
        let source = stage.path().join("source");
        let target = stage.path().join("target");
        fs::write(&target, b"unrelated").unwrap();

        match kind {
            "file" => fs::write(&source, b"selected").unwrap(),
            "link" => symlink(&target, &source).unwrap(),
            _ => fs::create_dir(&source).unwrap(),
        }

        let before = source.symlink_metadata().unwrap();
        remove(&source, &before, || Ok(())).unwrap();
        assert!(!entry_exists(&source).unwrap(), "{kind}");
        assert_eq!(fs::read(&target).unwrap(), b"unrelated");
        assert_eq!(fs::read_dir(stage.path()).unwrap().count(), 1);
    }
}

#[test]
fn mismatched_identity_restores_the_claimed_entry() {
    let stage = fixture();
    let selected = stage.path().join("selected");
    let source = stage.path().join("source");
    fs::write(&selected, b"selected").unwrap();
    fs::write(&source, b"different entry").unwrap();
    let before = selected.symlink_metadata().unwrap();

    let error = remove(&source, &before, || Ok(())).unwrap_err();

    assert!(error.to_string().contains("changed before cleanup claim"));
    assert_eq!(fs::read(&selected).unwrap(), b"selected");
    assert_eq!(fs::read(&source).unwrap(), b"different entry");
    assert_eq!(fs::read_dir(stage.path()).unwrap().count(), 2);
}

#[test]
fn rename_allowance_preserves_changed_data_and_permissions() {
    for change in ["data", "mode"] {
        let stage = fixture();
        let source = stage.path().join("source");
        fs::write(&source, b"selected").unwrap();
        fs::set_permissions(&source, fs::Permissions::from_mode(0o600)).unwrap();
        let before = source.symlink_metadata().unwrap();

        if change == "data" {
            fs::write(&source, b"new contents").unwrap();
        } else {
            fs::set_permissions(&source, fs::Permissions::from_mode(0o640)).unwrap();
        }

        assert!(remove(&source, &before, || Ok(())).is_err());
        let expected: &[u8] = if change == "data" {
            b"new contents"
        } else {
            b"selected"
        };
        assert_eq!(fs::read(&source).unwrap(), expected);
        assert_eq!(
            source.metadata().unwrap().mode() & 0o777,
            if change == "mode" { 0o640 } else { 0o600 }
        );
        assert_eq!(fs::read_dir(stage.path()).unwrap().count(), 1);
    }
}

#[test]
fn occupied_original_name_preserves_and_reports_recovery_data() {
    let stage = fixture();
    let source = stage.path().join("source");
    fs::write(&source, b"selected").unwrap();
    let before = source.symlink_metadata().unwrap();
    let claim = Claim::take(&source, stilra_sys::rename::exclusive).unwrap();
    let recovery = claim.recovery().join("entry");
    assert_eq!(claim.directory.metadata().unwrap().mode() & 0o077, 0);
    fs::write(&source, b"occupied").unwrap();

    let error = claim
        .remove(&before, || Err(io::Error::other("Destination changed")))
        .unwrap_err();

    assert!(error.to_string().contains("Destination changed"));
    assert!(error.to_string().contains(&recovery.display().to_string()));
    assert_eq!(fs::read(&source).unwrap(), b"occupied");
    assert_eq!(fs::read(&recovery).unwrap(), b"selected");
}

#[test]
fn nonempty_directory_is_restored_without_removing_children() {
    let stage = fixture();
    let source = stage.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("child"), b"retained").unwrap();
    let before = source.symlink_metadata().unwrap();

    let error = remove(&source, &before, || Ok(())).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::DirectoryNotEmpty);
    assert_eq!(fs::read(source.join("child")).unwrap(), b"retained");
    assert_eq!(fs::read_dir(stage.path()).unwrap().count(), 1);
}

#[test]
fn changes_after_claim_validation_are_restored() {
    let stage = fixture();
    let source = stage.path().join("source");
    fs::write(&source, b"selected").unwrap();
    let before = source.symlink_metadata().unwrap();
    let claim = Claim::take(&source, stilra_sys::rename::exclusive).unwrap();
    let held = claim.held();

    let error = claim
        .remove(&before, || fs::write(&held, b"changed contents"))
        .unwrap_err();

    assert_eq!(fs::read(&source).unwrap(), b"changed contents");
    assert!(error.to_string().contains("changed during cleanup"));
    assert_eq!(fs::read_dir(stage.path()).unwrap().count(), 1);
}

#[test]
fn unsupported_claim_preserves_source_and_removes_empty_storage() {
    let stage = fixture();
    let source = stage.path().join("source");
    fs::write(&source, b"retained").unwrap();

    let error = match Claim::take(&source, |_, _| Err(io::ErrorKind::Unsupported.into())) {
        Ok(_) => panic!("unsupported rename unexpectedly claimed the source"),
        Err(error) => error,
    };

    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    assert_eq!(fs::read(&source).unwrap(), b"retained");
    assert_eq!(fs::read_dir(stage.path()).unwrap().count(), 1);
}

#[test]
fn parent_rename_does_not_redirect_claim_removal_or_restoration() {
    for accept in [true, false] {
        let stage = fixture();
        let parent = stage.path().join("parent");
        let moved = stage.path().join("moved");
        fs::create_dir(&parent).unwrap();
        let source = parent.join("source");
        fs::write(&source, b"selected").unwrap();
        let before = source.symlink_metadata().unwrap();
        let claim = Claim::take(&source, stilra_sys::rename::exclusive).unwrap();
        fs::rename(&parent, &moved).unwrap();
        fs::create_dir(&parent).unwrap();
        fs::write(&source, b"different parent").unwrap();

        let result = claim.remove(&before, || {
            if accept {
                Ok(())
            } else {
                Err(io::Error::other("Retain source"))
            }
        });

        assert_eq!(result.is_ok(), accept);
        assert_eq!(fs::read(&source).unwrap(), b"different parent");
        if accept {
            assert_eq!(fs::read_dir(&moved).unwrap().count(), 0);
        } else {
            assert_eq!(fs::read(moved.join("source")).unwrap(), b"selected");
            assert_eq!(fs::read_dir(&moved).unwrap().count(), 1);
        }
    }
}
