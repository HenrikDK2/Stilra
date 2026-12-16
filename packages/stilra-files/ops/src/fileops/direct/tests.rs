use super::{copy::ignore_unsupported, *};
use std::sync::atomic::AtomicU64;
use stilra_os::file_tree::Stage;

#[test]
fn copy_direct_respects_replace_and_skips_staging() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-copy-").unwrap();
    let src = stage.path().join("src.txt");
    let dst = stage.path().join("dst.txt");
    fs::write(&src, b"hello phone").unwrap();

    let cancel = AtomicBool::new(false);
    let bytes = AtomicU64::new(0);
    copy_tree(&src, &dst, false, &cancel, &|n| {
        bytes.fetch_add(n, Ordering::Relaxed);
    })
    .unwrap();
    assert_eq!(fs::read(&dst).unwrap(), b"hello phone");
    assert_eq!(bytes.load(Ordering::Relaxed), 11);

    let err = copy_tree(&src, &dst, false, &cancel, &|_| {}).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);

    fs::write(&src, b"updated").unwrap();
    copy_tree(&src, &dst, true, &cancel, &|_| {}).unwrap();
    assert_eq!(fs::read(&dst).unwrap(), b"updated");
}

#[test]
fn move_direct_handles_conflicts_and_cleanup() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-move-").unwrap();
    let src = stage.path().join("src.txt");
    let dst = stage.path().join("dst.txt");
    fs::write(&src, b"from-phone").unwrap();
    fs::write(&dst, b"existing").unwrap();

    let cancel = AtomicBool::new(false);
    let err = move_path(&src, &dst, false, &cancel, &|_| {}).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);

    move_path(&src, &dst, true, &cancel, &|_| {}).unwrap();
    assert!(!src.exists());
    assert_eq!(fs::read(&dst).unwrap(), b"from-phone");
}

#[test]
fn cancelled_copy_cleans_partial_destination() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-cancel-").unwrap();
    let src = stage.path().join("src.bin");
    let dst = stage.path().join("dst.bin");
    fs::write(&src, vec![7u8; 4096]).unwrap();

    let cancel = AtomicBool::new(true);
    let err = copy_tree(&src, &dst, false, &cancel, &|_| {}).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Interrupted);
    assert!(!dst.exists());
}

#[test]
fn ignore_unsupported_handles_fuse_errnos() {
    for errno in [EINVAL, ENOSYS, EOPNOTSUPP] {
        let err = io::Error::from_raw_os_error(errno);
        assert!(ignore_unsupported(Err(err)).is_ok());
    }

    let perm = io::Error::from(io::ErrorKind::PermissionDenied);
    assert!(ignore_unsupported(Err(perm)).is_err());
}

#[test]
fn cancelled_directory_copy_removes_created_tree_and_keeps_source() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-tree-").unwrap();
    let src = stage.path().join("source");
    let dst = stage.path().join("destination");
    fs::create_dir(&src).unwrap();
    fs::write(src.join("payload"), b"content").unwrap();

    let cancel = AtomicBool::new(false);
    let error = copy_tree(&src, &dst, false, &cancel, &|bytes| {
        if bytes > 0 {
            cancel.store(true, Ordering::Relaxed);
        }
    })
    .unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(!dst.exists());
    assert_eq!(fs::read(src.join("payload")).unwrap(), b"content");
}

#[test]
fn rollback_preserves_unexpected_destination_entry() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-foreign-").unwrap();
    let src = stage.path().join("source");
    let dst = stage.path().join("destination");
    fs::create_dir(&src).unwrap();
    fs::write(src.join("payload"), b"content").unwrap();

    let cancel = AtomicBool::new(false);
    let error = copy_tree(&src, &dst, false, &cancel, &|bytes| {
        if bytes > 0 {
            fs::write(dst.join("foreign"), b"another writer").unwrap();
            cancel.store(true, Ordering::Relaxed);
        }
    })
    .unwrap_err();

    assert!(error.to_string().contains("partial copy cleanup failed"));
    assert_eq!(fs::read(dst.join("foreign")).unwrap(), b"another writer");
    assert!(!dst.join("payload").exists());
    assert_eq!(fs::read(src.join("payload")).unwrap(), b"content");
}

#[test]
fn replace_never_removes_the_source_containing_directory() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-ancestor-").unwrap();
    let dst = stage.path().join("parent");
    fs::create_dir(&dst).unwrap();
    let src = dst.join("payload");
    fs::write(&src, b"original").unwrap();
    let cancel = AtomicBool::new(false);

    assert!(copy_tree(&src, &dst, true, &cancel, &|_| {}).is_err());
    assert_eq!(fs::read(&src).unwrap(), b"original");
    assert!(move_path(&src, &dst, true, &cancel, &|_| {}).is_err());
    assert_eq!(fs::read(&src).unwrap(), b"original");
}

#[test]
fn replace_rejects_another_name_for_the_source_inode() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-same-").unwrap();
    let src = stage.path().join("source");
    let dst = stage.path().join("alias");
    fs::write(&src, b"original").unwrap();
    fs::hard_link(&src, &dst).unwrap();
    let cancel = AtomicBool::new(false);

    assert!(copy_tree(&src, &dst, true, &cancel, &|_| {}).is_err());
    assert!(move_path(&src, &dst, true, &cancel, &|_| {}).is_err());
    assert_eq!(fs::read(&src).unwrap(), b"original");
    assert_eq!(fs::read(&dst).unwrap(), b"original");
}

#[test]
fn unsupported_exclusive_move_preserves_late_collision() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-collision-").unwrap();
    let src = stage.path().join("source");
    let dst = stage.path().join("destination");
    fs::write(&src, b"original").unwrap();
    let cancel = AtomicBool::new(false);

    let error = move_with(
        &src,
        &dst,
        false,
        &cancel,
        &|_| {},
        |_, destination, replace| {
            assert!(!replace);
            fs::write(destination, b"another writer")?;
            Err(io::Error::from_raw_os_error(EOPNOTSUPP))
        },
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&src).unwrap(), b"original");
    assert_eq!(fs::read(&dst).unwrap(), b"another writer");
}

#[test]
fn unsupported_exclusive_move_copies_before_removing_source() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-fallback-").unwrap();
    let src = stage.path().join("source");
    let dst = stage.path().join("destination");
    fs::write(&src, b"original").unwrap();
    let cancel = AtomicBool::new(false);
    let unsupported = |_: &Path, _: &Path, _: bool| Err(io::Error::from_raw_os_error(EOPNOTSUPP));

    let error = move_with(
        &src,
        &dst,
        false,
        &cancel,
        &|bytes| {
            if bytes > 0 {
                cancel.store(true, Ordering::Relaxed);
            }
        },
        unsupported,
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert_eq!(fs::read(&src).unwrap(), b"original");
    assert!(!dst.exists());

    cancel.store(false, Ordering::Relaxed);
    move_with(&src, &dst, false, &cancel, &|_| {}, unsupported).unwrap();
    assert!(!src.exists());
    assert_eq!(fs::read(&dst).unwrap(), b"original");
}

#[test]
fn replacing_move_with_missing_source_preserves_destination() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-missing-").unwrap();
    let src = stage.path().join("missing");
    let dst = stage.path().join("destination");
    fs::write(&dst, b"existing").unwrap();
    let cancel = AtomicBool::new(false);

    let error = move_path(&src, &dst, true, &cancel, &|_| {}).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert_eq!(fs::read(&dst).unwrap(), b"existing");
}

#[test]
fn fallback_move_reports_published_copy_and_keeps_replaced_source() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-race-").unwrap();
    let src = stage.path().join("source");
    let dst = stage.path().join("destination");
    fs::write(&src, b"original").unwrap();

    let error = move_with(
        &src,
        &dst,
        false,
        &AtomicBool::new(false),
        &|bytes| {
            if bytes > 0 {
                fs::rename(&src, stage.path().join("moved")).unwrap();
                fs::write(&src, b"replacement").unwrap();
            }
        },
        |_, _, _| Err(io::Error::from_raw_os_error(EOPNOTSUPP)),
    )
    .unwrap_err();

    assert!(error.get_ref().unwrap().is::<Published>());
    assert_eq!(fs::read(&dst).unwrap(), b"original");
    assert_eq!(fs::read(&src).unwrap(), b"replacement");
}

#[test]
fn fallback_move_keeps_new_children_changed_files_and_unpublished_sources() {
    for race in ["new", "edited", "replaced"] {
        let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-tree-").unwrap();
        let src = stage.path().join("source");
        let dst = stage.path().join("destination");
        fs::create_dir(&src).unwrap();
        fs::write(src.join("file"), b"original").unwrap();

        let result = move_with(
            &src,
            &dst,
            false,
            &AtomicBool::new(false),
            &|bytes| {
                if bytes == 0 {
                    return;
                }

                match race {
                    "new" => fs::write(src.join("new"), b"late").unwrap(),
                    "edited" => fs::write(src.join("file"), b"edited").unwrap(),
                    _ => {
                        fs::rename(dst.join("file"), dst.join("other")).unwrap();
                        fs::write(dst.join("file"), b"replacement").unwrap();
                    }
                }
            },
            |_, _, _| Err(io::Error::from_raw_os_error(EOPNOTSUPP)),
        );
        assert!(result.is_err(), "{race}");

        let wanted: &[u8] = if race == "edited" {
            b"edited"
        } else {
            b"original"
        };
        assert_eq!(fs::read(src.join("file")).unwrap(), wanted);

        if race == "new" {
            assert_eq!(fs::read(src.join("new")).unwrap(), b"late");
        }

        if race == "replaced" {
            assert_eq!(fs::read(dst.join("file")).unwrap(), b"replacement");
        }
    }
}

#[test]
fn fallback_move_leaves_all_hard_links_intact() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-links-").unwrap();
    let src = stage.path().join("source");
    let dst = stage.path().join("destination");
    fs::create_dir(&src).unwrap();
    fs::write(src.join("file"), b"original").unwrap();
    fs::hard_link(src.join("file"), src.join("alias")).unwrap();

    let result = move_with(
        &src,
        &dst,
        false,
        &AtomicBool::new(false),
        &|_| {},
        |_, _, _| Err(io::Error::from_raw_os_error(EOPNOTSUPP)),
    );

    assert!(result.is_err());
    assert_eq!(fs::read(src.join("file")).unwrap(), b"original");
    assert_eq!(fs::read(src.join("alias")).unwrap(), b"original");
}

#[test]
fn copy_starts_private_and_drops_privileged_mode_bits() {
    use std::os::unix::fs::PermissionsExt;
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".direct-mode-").unwrap();
    let src = stage.path().join("source");
    let dst = stage.path().join("destination");
    fs::create_dir(&src).unwrap();
    fs::write(src.join("file"), b"original").unwrap();
    fs::set_permissions(src.join("file"), fs::Permissions::from_mode(0o6755)).unwrap();
    let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o7777;

    copy_tree(&src, &dst, false, &AtomicBool::new(false), &|_| {
        assert_eq!(mode(&dst) & 0o077, 0);
        assert_eq!(mode(&dst.join("file")) & 0o077, 0);
    })
    .unwrap();
    assert_eq!(mode(&dst.join("file")), 0o755);
}
