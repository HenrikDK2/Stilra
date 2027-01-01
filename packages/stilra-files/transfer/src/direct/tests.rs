#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{copy::ignore_unsupported, *};
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use stilra_os_files::file_tree::Stage;

mod moves;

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
