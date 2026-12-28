use super::*;
use std::{os::unix::fs::symlink, process::Command};

fn scratch(name: &str) -> std::path::PathBuf {
    let directory =
        std::env::temp_dir().join(format!("stilra-sys-fs-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    directory
}

#[test]
fn only_regular_files_open_and_devices_and_fifos_are_rejected() {
    let directory = scratch("regular");
    let file = directory.join("file");
    let fifo = directory.join("fifo");
    let device_link = directory.join("device");
    let file_link = directory.join("link");

    fs::write(&file, b"data").unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    symlink("/dev/null", &device_link).unwrap();
    symlink(&file, &file_link).unwrap();

    assert_eq!(read_regular_limited(&file, 16).unwrap(), b"data");
    assert_eq!(read_regular_limited(&file_link, 16).unwrap(), b"data");
    assert!(open_regular(&file).is_ok());

    for path in [Path::new("/dev/null"), &fifo, &device_link, &directory] {
        let error = open_regular_follow_links(path).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{path:?}");
        assert!(read_regular_limited(path, 16).is_err());
    }

    for path in [&file_link, &device_link] {
        assert!(open_regular(path).is_err(), "{path:?}");
    }

    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn unlink_at_removes_files_symlinks_and_empty_dirs_and_rejects_bad_names() {
    use std::{
        ffi::OsStr,
        os::{fd::AsFd, unix::ffi::OsStrExt},
    };

    let directory = scratch("unlink-at");
    let file = directory.join("file");
    let target = directory.join("target");
    let link = directory.join("link");
    let subdir = directory.join("subdir");
    let nested = directory.join("nonempty");

    fs::write(&file, b"hello").unwrap();
    fs::write(&target, b"keep").unwrap();
    symlink(&target, &link).unwrap();
    fs::create_dir(&subdir).unwrap();
    fs::create_dir(&nested).unwrap();
    fs::write(nested.join("child"), b"x").unwrap();

    let dir_fd = open_directory(&directory).unwrap();

    // Reject traversal, empty, separator, and NUL names.
    for bad in [
        OsStr::new(""),
        OsStr::new("."),
        OsStr::new(".."),
        OsStr::new("a/b"),
        OsStr::new("/a"),
        OsStr::new("a/"),
        OsStr::from_bytes(b"a\0b"),
    ] {
        let err = unlink_at(dir_fd.as_fd(), bad, false).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{bad:?}");
        let err = unlink_at(dir_fd.as_fd(), bad, true).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{bad:?}");
    }

    // Unlink regular file.
    unlink_at(dir_fd.as_fd(), OsStr::new("file"), false).unwrap();
    assert!(!file.exists());

    // Unlink symlink without touching its target.
    unlink_at(dir_fd.as_fd(), OsStr::new("link"), false).unwrap();
    assert!(link.symlink_metadata().is_err());
    assert_eq!(fs::read(&target).unwrap(), b"keep");

    // Directory requires directory_entry = true and must be empty.
    assert!(unlink_at(dir_fd.as_fd(), OsStr::new("subdir"), false).is_err());
    assert!(unlink_at(dir_fd.as_fd(), OsStr::new("nonempty"), true).is_err());
    unlink_at(dir_fd.as_fd(), OsStr::new("subdir"), true).unwrap();
    assert!(!subdir.exists());

    drop(dir_fd);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn mount_id_matches_parent_on_same_mount_and_differs_across_mounts() {
    use std::os::fd::AsFd;

    let directory = scratch("mount-id");
    let file = directory.join("file");
    fs::write(&file, b"data").unwrap();

    let dir_opath = open_search_directory(&directory).unwrap();
    let opened_file = open_regular(&file).unwrap();
    let parent_mount = mount_id(dir_opath.as_fd()).unwrap();
    let child_mount = mount_id(opened_file.as_fd()).unwrap();
    assert_eq!(parent_mount, child_mount);

    let root_fd = open_search_directory(Path::new("/")).unwrap();
    let proc_fd = open_search_directory(Path::new("/proc")).unwrap();
    assert_ne!(
        mount_id(root_fd.as_fd()).unwrap(),
        mount_id(proc_fd.as_fd()).unwrap()
    );

    drop(opened_file);
    drop(dir_opath);
    fs::remove_dir_all(directory).unwrap();
}
