use super::*;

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
        Syscalls {
            rename: |_: &Path, destination: &Path, replace: bool| {
                assert!(!replace);
                fs::write(destination, b"another writer")?;
                Err(io::Error::from_raw_os_error(EOPNOTSUPP))
            },
            sync_folder: File::sync_all,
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
        Syscalls {
            rename: unsupported,
            sync_folder: File::sync_all,
        },
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert_eq!(fs::read(&src).unwrap(), b"original");
    assert!(!dst.exists());

    cancel.store(false, Ordering::Relaxed);
    move_with(
        &src,
        &dst,
        false,
        &cancel,
        &|_| {},
        Syscalls {
            rename: unsupported,
            sync_folder: File::sync_all,
        },
    )
    .unwrap();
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
        Syscalls {
            rename: |_: &Path, _: &Path, _| Err(io::Error::from_raw_os_error(EOPNOTSUPP)),
            sync_folder: File::sync_all,
        },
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
            Syscalls {
                rename: |_: &Path, _: &Path, _| Err(io::Error::from_raw_os_error(EOPNOTSUPP)),
                sync_folder: File::sync_all,
            },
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
        Syscalls {
            rename: |_: &Path, _: &Path, _| Err(io::Error::from_raw_os_error(EOPNOTSUPP)),
            sync_folder: File::sync_all,
        },
    );

    assert!(result.is_err());
    assert_eq!(fs::read(src.join("file")).unwrap(), b"original");
    assert_eq!(fs::read(src.join("alias")).unwrap(), b"original");
}

#[test]
fn a_direct_move_flushes_its_folder_before_deleting_the_source() {
    use std::cell::Cell;

    for (error, source_kept) in [(None, false), (Some(EOPNOTSUPP), false), (Some(5), true)] {
        let area = Stage::with_prefix(&std::env::temp_dir(), ".direct-order-").unwrap();
        let (src, dst) = (area.path().join("source"), area.path().join("destination"));
        fs::create_dir(&src).unwrap();
        fs::write(src.join("file"), b"original").unwrap();
        let flushed = Cell::new(false);

        let result = move_with(
            &src,
            &dst,
            false,
            &AtomicBool::new(false),
            &|_| {},
            Syscalls {
                rename: |_: &Path, _: &Path, _| Err(io::Error::from_raw_os_error(EOPNOTSUPP)),
                sync_folder: |_: &File| {
                    // The copy is complete and the source still whole.
                    assert_eq!(fs::read(src.join("file")).unwrap(), b"original");
                    assert_eq!(fs::read(dst.join("file")).unwrap(), b"original");
                    flushed.set(true);
                    error.map_or(Ok(()), |code| Err(io::Error::from_raw_os_error(code)))
                },
            },
        );

        assert!(flushed.get());
        assert_eq!(result.is_err(), source_kept, "{error:?}");
        assert_eq!(src.join("file").exists(), source_kept);
        assert_eq!(fs::read(dst.join("file")).unwrap(), b"original");
        if let Err(error) = result {
            assert!(error.get_ref().unwrap().is::<Published>());
        }
    }
}
