use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;
use crate::file_tree::Stage;

mod guards;

const CLEAN_MOUNTS: &[u8] = b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n";

fn clean_mounts() -> io::Result<Vec<u8>> {
    Ok(CLEAN_MOUNTS.to_vec())
}

fn remove_verified_target_with(
    path: &Path,
    seen: Seen,
    mountinfo: impl FnMut() -> io::Result<Vec<u8>>,
) -> io::Result<()> {
    remove_verified_target_using(path, seen, mountinfo, real_mount_id, |parent, name| {
        open_directory(&proc_fd_child(parent, name))
    })
}

fn scratch() -> Stage {
    let base = fs::canonicalize(std::env::temp_dir()).unwrap();
    Stage::with_prefix(&base, ".elevated-remove-").unwrap()
}

#[test]
fn seen_encode_and_parse_roundtrip_and_reject_invalid() {
    let stage = scratch();
    let file = stage.path().join("file");
    let subdir = stage.path().join("dir");
    let link = stage.path().join("link");
    fs::write(&file, b"data").unwrap();
    fs::create_dir(&subdir).unwrap();
    symlink(&file, &link).unwrap();

    for path in [&file, &subdir, &link] {
        let seen = Seen::of(path).unwrap();
        let encoded = seen.encode();
        assert_eq!(Seen::parse(&encoded), Some(seen), "{encoded}");
    }

    for invalid in [
        "",
        "100000:1",
        "100000:1:2:3",
        "0:1:2",
        "170000:1:2",
        "030000:1:2",
        "000755:1:2",
        "100755:1:2",
        "80000:1:2",
        "+100000:1:2",
        "100000:+1:2",
        "100000:1:+2",
        "-100000:1:2",
        "100000:abc:2",
        "100000:1:999999999999999999999",
    ] {
        assert_eq!(Seen::parse(invalid), None, "{invalid}");
    }
}

#[test]
fn remove_verified_target_deletes_file_symlink_and_nested_tree_under_user_dir() {
    let stage = scratch();

    // Regular file inside user-owned directory.
    let file = stage.path().join("regular");
    fs::write(&file, b"hello").unwrap();
    let file_seen = Seen::of(&file).unwrap();
    remove_verified_target_with(&file, file_seen, clean_mounts).unwrap();
    assert!(!file.exists());

    // Symlink to a kept file and symlink to a kept directory: targets must survive.
    let kept_file = stage.path().join("kept-file");
    let kept_dir = stage.path().join("kept-dir");
    fs::write(&kept_file, b"preserve").unwrap();
    fs::create_dir(&kept_dir).unwrap();
    fs::write(kept_dir.join("inside"), b"safe").unwrap();

    let file_link = stage.path().join("file-link");
    let dir_link = stage.path().join("dir-link");
    symlink(&kept_file, &file_link).unwrap();
    symlink(&kept_dir, &dir_link).unwrap();

    let fl_seen = Seen::of(&file_link).unwrap();
    remove_verified_target_with(&file_link, fl_seen, clean_mounts).unwrap();
    assert!(file_link.symlink_metadata().is_err());
    assert_eq!(fs::read(&kept_file).unwrap(), b"preserve");

    let dl_seen = Seen::of(&dir_link).unwrap();
    remove_verified_target_with(&dir_link, dl_seen, clean_mounts).unwrap();
    assert!(dir_link.symlink_metadata().is_err());
    assert_eq!(fs::read(kept_dir.join("inside")).unwrap(), b"safe");

    // Nested directory tree containing files, subdirs, and symlinks to outside targets.
    let tree = stage.path().join("tree");
    fs::create_dir_all(tree.join("a/b")).unwrap();
    fs::write(tree.join("root.txt"), b"1").unwrap();
    fs::write(tree.join("a/b/deep.txt"), b"2").unwrap();
    symlink(&kept_dir, tree.join("a/link-to-kept")).unwrap();
    symlink(&kept_file, tree.join("link-to-file")).unwrap();

    let tree_seen = Seen::of(&tree).unwrap();
    remove_verified_target_with(&tree, tree_seen, clean_mounts).unwrap();
    assert!(!tree.exists());
    assert_eq!(fs::read(&kept_file).unwrap(), b"preserve");
    assert_eq!(fs::read(kept_dir.join("inside")).unwrap(), b"safe");
}

#[test]
fn remove_verified_target_rejects_symlink_ancestor_changed_seen_and_invalid_paths() {
    let stage = scratch();
    let real_parent = stage.path().join("real");
    fs::create_dir(&real_parent).unwrap();
    let victim = real_parent.join("victim");
    fs::write(&victim, b"x").unwrap();
    let seen = Seen::of(&victim).unwrap();

    // Symlink in ancestor chain must be rejected without following (ENOTDIR or ELOOP).
    let link_parent = stage.path().join("alias");
    symlink(&real_parent, &link_parent).unwrap();
    let err =
        remove_verified_target_with(&link_parent.join("victim"), seen, clean_mounts).unwrap_err();
    assert!(
        err.kind() == io::ErrorKind::NotADirectory || err.raw_os_error() == Some(ELOOP),
        "{err}"
    );
    assert!(victim.exists());

    // Replaced file (different inode / Seen) must be rejected.
    let other = stage.path().join("other");
    fs::write(&other, b"y").unwrap();
    let other_seen = Seen::of(&other).unwrap();
    let err = remove_verified_target_with(&victim, other_seen, clean_mounts).unwrap_err();
    assert!(err.to_string().contains("Changed since the error"), "{err}");
    assert!(victim.exists());

    // Invalid paths: relative, ., .., /.
    let dot_existing = real_parent.join(".").join("victim");
    for bad in [
        Path::new("relative/path"),
        dot_existing.as_path(),
        Path::new("/tmp/./file"),
        Path::new("/tmp/../etc/passwd"),
        Path::new("/"),
    ] {
        let err = remove_verified_target_with(bad, seen, clean_mounts).unwrap_err();
        assert!(
            err.to_string().contains("Not a valid elevated target path"),
            "{bad:?}: {err}"
        );
    }

    assert!(victim.exists());
}

#[test]
fn remove_verified_target_rejects_mounts_inner_bind_mounts_and_bad_mountinfo() {
    let stage = scratch();
    let tree = stage.path().join("tree");
    fs::create_dir_all(tree.join("mnt")).unwrap();
    fs::write(tree.join("mnt/file"), b"keep").unwrap();
    let seen = Seen::of(&tree).unwrap();

    // Exact mount point target.
    let exact = format!(
        "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
         22 21 8:1 /other {} rw - ext4 /dev/sda1 rw\n",
        tree.display()
    );
    let err =
        remove_verified_target_with(&tree, seen, || Ok(exact.as_bytes().to_vec())).unwrap_err();
    assert!(
        err.to_string().contains("Mount points are not removed"),
        "{err}"
    );
    assert!(tree.join("mnt/file").exists());

    // Bind mount inside target directory.
    let inner = format!(
        "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
         22 21 8:1 /other {}/mnt rw - ext4 /dev/sda1 rw\n",
        tree.display()
    );
    let err =
        remove_verified_target_with(&tree, seen, || Ok(inner.as_bytes().to_vec())).unwrap_err();
    assert!(
        err.to_string().contains("Contains a mounted filesystem"),
        "{err}"
    );
    assert!(tree.join("mnt/file").exists());

    // Regular file bind mount is also refused via mountinfo.
    let mounted_file = tree.join("mnt/file");
    let file_seen = Seen::of(&mounted_file).unwrap();
    let file_bind = format!(
        "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
         22 21 8:1 /other {} rw - ext4 /dev/sda1 rw\n",
        mounted_file.display()
    );
    let err = remove_verified_target_with(&mounted_file, file_seen, || {
        Ok(file_bind.as_bytes().to_vec())
    })
    .unwrap_err();
    assert!(
        err.to_string().contains("Mount points are not removed"),
        "{err}"
    );
    assert!(mounted_file.exists());

    // Empty mountinfo fails closed.
    let err = remove_verified_target_with(&tree, seen, || Ok(Vec::new())).unwrap_err();
    assert!(
        err.to_string().contains("Mount table is unavailable"),
        "{err}"
    );

    // Unreadable mountinfo fails closed.
    let err =
        remove_verified_target_with(&tree, seen, || Err(io::ErrorKind::PermissionDenied.into()))
            .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);

    // Real live mount (/proc) is refused.
    let proc_path = Path::new("/proc");
    let err = remove_verified_target(proc_path, Seen::of(proc_path).unwrap()).unwrap_err();
    assert!(
        err.to_string().contains("Mount points are not removed"),
        "{err}"
    );
}

#[test]
fn installed_remove_helper_rejects_relative_wrong_name_and_writable_dir() {
    assert!(installed_remove_helper(Path::new("libexec/stilra-files-remove")).is_err());
    assert!(installed_remove_helper(Path::new("/usr/bin/true")).is_err());
    assert!(
        installed_remove_helper(Path::new("/nix/store/../libexec/stilra-files-remove")).is_err()
    );

    let stage = scratch();
    let libexec = stage.path().join("libexec");
    fs::create_dir(&libexec).unwrap();
    fs::set_permissions(&libexec, fs::Permissions::from_mode(0o777)).unwrap();
    let helper = libexec.join("stilra-files-remove");
    fs::write(&helper, b"untrusted").unwrap();
    assert!(installed_remove_helper(&helper).is_err());
}
