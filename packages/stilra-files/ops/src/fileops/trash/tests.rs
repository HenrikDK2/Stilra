use super::*;

#[test]
fn direct_undo_backup_restores_without_overwriting() {
    let stage = stilra_os::file_tree::Stage::with_prefix(Path::new("/tmp"), ".undo-").unwrap();
    let source = stage.path().join("photo");
    let root = stage.path().join("Trash");
    fs::write(&source, b"photo").unwrap();
    let cancel = AtomicBool::new(false);
    let stored = put_at(
        &source,
        &cancel,
        effective_uid().unwrap(),
        (root, source.clone(), true),
        true,
        None,
    )
    .unwrap();

    assert!(!source.exists());
    fs::write(&source, b"another item").unwrap();
    assert!(stored.apply(false, &cancel).is_err());
    assert_eq!(fs::read(&source).unwrap(), b"another item");
    fs::remove_file(&source).unwrap();
    stored.apply(false, &cancel).unwrap();
    assert_eq!(fs::read(&source).unwrap(), b"photo");
}

#[test]
fn trash_unsupported_error_formats_and_downcasts() {
    let error = io::Error::new(io::ErrorKind::Unsupported, TrashUnsupported);
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    assert!(
        error
            .get_ref()
            .is_some_and(|inner| inner.is::<TrashUnsupported>())
    );
    assert!(error.to_string().contains("delete permanently"));
}

#[test]
fn virtual_fs_path_is_rejected_before_exdev() {
    let virtual_path = Path::new("/run/user/1000/gvfs/mtp:host=Phone/DCIM/photo.jpg");
    let cancel = AtomicBool::new(false);
    let error = put_with(virtual_path, &cancel, None, |path| path == virtual_path)
        .err()
        .expect("virtual path must fail");
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    assert!(
        error
            .get_ref()
            .is_some_and(|inner| inner.is::<TrashUnsupported>())
    );
}

#[test]
fn cancelled_trash_does_not_probe_virtual_filesystem() {
    let cancel = AtomicBool::new(true);
    let error = put_with(Path::new("/unused"), &cancel, None, |_| {
        panic!("cancelled Trash must not probe the filesystem")
    })
    .err()
    .expect("cancelled Trash must fail");
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
}

#[test]
fn redoing_archive_cleanup_rejects_replaced_sources() {
    let dir = stilra_os::file_tree::Stage::with_prefix(Path::new("/tmp"), ".trash-").unwrap();
    let source = dir.path().join("archive.zip");
    fs::write(&source, b"zip").unwrap();
    let stamp = Stamp::from(&source.symlink_metadata().unwrap());
    let cancel = AtomicBool::new(false);
    let stored = put_at(
        &source,
        &cancel,
        effective_uid().unwrap(),
        (dir.path().join("Trash"), source.clone(), true),
        false,
        Some(stamp),
    )
    .unwrap();
    stored.apply(false, &cancel).unwrap();
    fs::rename(&source, dir.path().join("previous")).unwrap();
    fs::write(&source, b"new").unwrap();
    assert!(stored.apply(true, &cancel).is_err());
    assert_eq!(fs::read(source).unwrap(), b"new");
    assert!(!stored.record.exists());
}

#[test]
fn folder_containing_a_mount_is_not_trashed() {
    let stage =
        stilra_os::file_tree::Stage::with_prefix(Path::new("/tmp"), ".mount-trash-").unwrap();
    let shared = stage.path().join("shared");
    let folder = stage.path().join("folder");
    fs::create_dir_all(&shared).unwrap();
    fs::create_dir_all(folder.join("mnt")).unwrap();
    let mounted = std::process::Command::new("mount")
        .arg("--bind")
        .arg(&shared)
        .arg(folder.join("mnt"))
        .status()
        .is_ok_and(|status| status.success());
    if !mounted {
        eprintln!("skipped: bind mounts need privileges");
        return;
    }
    let cancel = AtomicBool::new(false);
    let result = put_at(
        &folder,
        &cancel,
        effective_uid().unwrap(),
        (stage.path().join("Trash"), folder.clone(), true),
        true,
        None,
    );
    let _ = std::process::Command::new("umount")
        .arg(folder.join("mnt"))
        .status();
    assert!(result.is_err());
    assert!(folder.exists());
}
#[test]
fn trash_redo_leaves_replacement_in_place() {
    let stage = stilra_os::file_tree::Stage::with_prefix(Path::new("/tmp"), ".undo-").unwrap();
    let source = stage.path().join("photo");
    let root = stage.path().join("Trash");
    fs::write(&source, b"photo").unwrap();
    let cancel = AtomicBool::new(false);
    let entry = put_at(
        &source,
        &cancel,
        effective_uid().unwrap(),
        (root, source.clone(), true),
        false,
        None,
    )
    .unwrap();
    entry.apply(false, &cancel).unwrap();
    fs::rename(&source, stage.path().join("original")).unwrap();
    fs::write(&source, b"new photo").unwrap();
    let outcome = entry.apply(true, &cancel);
    assert!(source.exists() && outcome.is_err());
}
