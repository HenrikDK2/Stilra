use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;

fn temp_dir(label: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/stilra-elev-{label}-{}-{}",
        std::process::id(),
        crate::random::hex(4).unwrap()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o1777)).unwrap();
    dir
}

fn subtree_fixture(label: &str) -> (PathBuf, PathBuf, PathBuf, File, Seen, u32) {
    let dir = temp_dir(label);
    let root = dir.join("root");
    let sub = root.join("sub");
    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join("data"), b"x").unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();

    let parent_fd = open_path(&dir, O_DIRECTORY).unwrap();
    let root_meta = fs::symlink_metadata(&root).unwrap();
    let root_seen = Seen::from_metadata(&root_meta);
    let my_uid = root_meta.uid();

    (dir, root, sub, parent_fd, root_seen, my_uid)
}

#[test]
fn check_mounts_rejects_bind_mount_inside_target_and_unreadable_or_empty_mountinfo() {
    let target = Path::new("/opt/target");
    let bind_inside = b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
                        22 21 8:1 /other /opt/target/mnt rw - ext4 /dev/sda1 rw\n"
        .to_vec();
    let err = check_mounts(
        target,
        100,
        100,
        Ok(bind_inside),
        "Mount points are not removed",
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("Contains a mounted filesystem"),
        "{err}"
    );

    let exact = b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
                  22 21 8:1 /other /opt/target rw - ext4 /dev/sda1 rw\n"
        .to_vec();
    let err =
        check_mounts(target, 100, 100, Ok(exact), "Mount points are not removed").unwrap_err();
    assert!(
        err.to_string().contains("Mount points are not removed"),
        "{err}"
    );

    let sibling = b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
                    22 21 8:1 /other /opt/target2 rw - ext4 /dev/sda1 rw\n"
        .to_vec();
    assert!(
        check_mounts(
            target,
            100,
            100,
            Ok(sibling.clone()),
            "Mount points are not removed"
        )
        .is_ok()
    );

    let cross_dev = check_mounts(
        target,
        100,
        101,
        Ok(sibling),
        "Mount points are not removed",
    )
    .unwrap_err();
    assert!(
        cross_dev
            .to_string()
            .contains("Mount points are not removed"),
        "{cross_dev}"
    );

    let unreadable = check_mounts(
        target,
        100,
        100,
        Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied")),
        "Mount points are not removed",
    );
    assert!(unreadable.is_err());

    let empty = check_mounts(
        target,
        100,
        100,
        Ok(Vec::new()),
        "Mount points are not removed",
    )
    .unwrap_err();
    assert!(
        empty.to_string().contains("Mount table is unavailable"),
        "{empty}"
    );
}

#[test]
fn verify_recursive_subtree_rejects_untrusted_and_writable_dirs() {
    let (dir, root, sub, parent_fd, root_seen, my_uid) = subtree_fixture("chown-dirs");

    if my_uid != 0 {
        let err = verify_recursive_subtree_with(
            &root,
            &parent_fd,
            OsStr::new("root"),
            root_seen,
            |meta| is_trusted_mode(meta.uid(), meta.mode()),
            |meta| meta.uid() == 0,
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("mutable or non-root directory"),
            "{err}"
        );
    }

    let owner_dir = |meta: &fs::Metadata| meta.uid() == my_uid && meta.mode() & 0o022 == 0;
    let owner_entry = |meta: &fs::Metadata| meta.uid() == my_uid;

    verify_recursive_subtree_with(
        &root,
        &parent_fd,
        OsStr::new("root"),
        root_seen,
        owner_dir,
        owner_entry,
    )
    .unwrap();

    for mode in [0o775, 0o757, 0o1777] {
        fs::set_permissions(&sub, fs::Permissions::from_mode(mode)).unwrap();
        let err = verify_recursive_subtree_with(
            &root,
            &parent_fd,
            OsStr::new("root"),
            root_seen,
            owner_dir,
            owner_entry,
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("mutable or non-root subtree"),
            "mode {mode:#o}: {err}"
        );
    }

    fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(verified_elevated_chown_target(&root, true).is_err());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn verify_recursive_subtree_rejects_symlinks_non_root_files_unreadable_and_swapped() {
    let (dir, root, sub, parent_fd, root_seen, my_uid) = subtree_fixture("chown-items");
    let owner_dir = |meta: &fs::Metadata| meta.uid() == my_uid && meta.mode() & 0o022 == 0;
    let owner_entry = |meta: &fs::Metadata| meta.uid() == my_uid;

    let link = sub.join("link");
    symlink("/etc/passwd", &link).unwrap();
    let link_err = verify_recursive_subtree_with(
        &root,
        &parent_fd,
        OsStr::new("root"),
        root_seen,
        owner_dir,
        owner_entry,
    )
    .unwrap_err();
    assert!(
        link_err.to_string().contains("symbolic links"),
        "{link_err}"
    );
    fs::remove_file(&link).unwrap();

    if my_uid != 0 {
        let file_err = verify_recursive_subtree_with(
            &root,
            &parent_fd,
            OsStr::new("root"),
            root_seen,
            owner_dir,
            |meta| meta.uid() == 0,
        )
        .unwrap_err();
        assert!(
            file_err.to_string().contains("non-root subtree"),
            "{file_err}"
        );

        fs::set_permissions(&sub, fs::Permissions::from_mode(0o000)).unwrap();
        let unreadable = verify_recursive_subtree_with(
            &root,
            &parent_fd,
            OsStr::new("root"),
            root_seen,
            owner_dir,
            owner_entry,
        );
        fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(unreadable.is_err());
    }

    let wrong_seen = Seen {
        ino: root_seen.ino.wrapping_add(1),
        ..root_seen
    };
    let swapped_err = verify_recursive_subtree_with(
        &root,
        &parent_fd,
        OsStr::new("root"),
        wrong_seen,
        owner_dir,
        owner_entry,
    )
    .unwrap_err();
    assert!(
        swapped_err
            .to_string()
            .contains("Changed during verification"),
        "{swapped_err}"
    );

    fs::remove_dir_all(&dir).unwrap();
}
