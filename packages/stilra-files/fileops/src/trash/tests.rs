#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use super::*;

#[test]
fn direct_undo_backup_restores_without_overwriting() {
    let stage =
        stilra_os_files::file_tree::Stage::with_prefix(Path::new("/tmp"), ".undo-").unwrap();
    let source = stage.path().join("photo");
    let root = stage.path().join("Trash");
    fs::write(&source, b"photo").unwrap();
    let cancel = AtomicBool::new(false);
    let stored = put_at(
        &source,
        &cancel,
        effective_uid().unwrap(),
        TrashLocation {
            root,
            original: source.clone(),
            home: true,
        },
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
    let dir = stilra_os_files::file_tree::Stage::with_prefix(Path::new("/tmp"), ".trash-").unwrap();
    let source = dir.path().join("archive.zip");
    fs::write(&source, b"zip").unwrap();
    let stamp = Stamp::from(&source.symlink_metadata().unwrap());
    let cancel = AtomicBool::new(false);
    let stored = put_at(
        &source,
        &cancel,
        effective_uid().unwrap(),
        TrashLocation {
            root: dir.path().join("Trash"),
            original: source.clone(),
            home: true,
        },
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
        stilra_os_files::file_tree::Stage::with_prefix(Path::new("/tmp"), ".mount-trash-").unwrap();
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
        TrashLocation {
            root: stage.path().join("Trash"),
            original: folder.clone(),
            home: true,
        },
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
    let stage =
        stilra_os_files::file_tree::Stage::with_prefix(Path::new("/tmp"), ".undo-").unwrap();
    let source = stage.path().join("photo");
    let root = stage.path().join("Trash");
    fs::write(&source, b"photo").unwrap();
    let cancel = AtomicBool::new(false);
    let entry = put_at(
        &source,
        &cancel,
        effective_uid().unwrap(),
        TrashLocation {
            root,
            original: source.clone(),
            home: true,
        },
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

#[test]
fn read_only_folder_moves_to_trash_and_back_with_its_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let stage =
        stilra_os_files::file_tree::Stage::with_prefix(Path::new("/tmp"), ".undo-").unwrap();
    let source = stage.path().join("folder");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("file"), b"content").unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o555)).unwrap();
    let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
    let cancel = AtomicBool::new(false);
    let stored = put_at(
        &source,
        &cancel,
        effective_uid().unwrap(),
        TrashLocation {
            root: stage.path().join("Trash"),
            original: source.clone(),
            home: true,
        },
        false,
        None,
    )
    .unwrap();
    assert!(!source.exists());
    assert_eq!(mode(&stored.destination), 0o555);

    stored.apply(false, &cancel).unwrap();
    assert_eq!(mode(&source), 0o555);
    assert_eq!(fs::read(source.join("file")).unwrap(), b"content");
}

#[test]
fn item_trashed_through_a_linked_folder_can_be_restored() {
    let data = stilra_os_api::xdg::data_home().unwrap();
    fs::create_dir_all(&data).unwrap();
    let area = stilra_os_files::file_tree::Stage::with_prefix(&data, ".linked-trash-").unwrap();
    let real = area.path().join("real");
    let link = area.path().join("link");
    fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    fs::write(link.join("note"), b"kept").unwrap();

    let stored = put(&link.join("note"), &AtomicBool::new(false)).unwrap();
    assert!(!real.join("note").exists());
    let restored = restore(&stored.destination);

    if restored.is_err() {
        let _ = stored.apply(false, &AtomicBool::new(false));
    }
    restored.unwrap();
    assert_eq!(fs::read(real.join("note")).unwrap(), b"kept");
}

#[test]
fn bind_mounted_folder_uses_its_own_trash_on_the_same_device() {
    let data = stilra_os_api::xdg::data_home().unwrap();
    fs::create_dir_all(&data).unwrap();
    let area = stilra_os_files::file_tree::Stage::with_prefix(&data, ".bound-trash-").unwrap();
    let area = area.path().canonicalize().unwrap();
    let bound = area.join("Documents");
    fs::create_dir(&bound).unwrap();
    for file in [area.join("near"), bound.join("note")] {
        fs::write(file, b"text").unwrap();
    }
    let mounts = format!(
        "1 0 8:1 / / rw - ext4 /dev/sda1 rw\n2 1 8:1 /persist/Documents {} rw - ext4 /dev/sda1 rw\n",
        bound.display()
    );
    let mut cache = super::super::batch_cache::BatchCache::with_mounts(&mounts);

    // A rename never crosses mounts, even between two views of one filesystem.
    let TrashLocation {
        root,
        original,
        home,
    } = location_cached(&bound.join("note"), 7, &mut cache).unwrap();
    assert_eq!(root, bound.join(".Trash-7"));
    assert_eq!((original.as_path(), home), (Path::new("note"), false));

    let TrashLocation {
        root,
        original,
        home,
    } = location_cached(&area.join("near"), 7, &mut cache).unwrap();
    assert_eq!(root, data.join("Trash"));
    assert_eq!((original, home), (area.join("near"), true));
}
