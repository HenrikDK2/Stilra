use super::*;

const CLEAN_MOUNTS: &[u8] = b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n";

fn trusted_non_mount_dir() -> PathBuf {
    for candidate in ["/etc", "/usr/bin", "/usr", "/var"] {
        let path = Path::new(candidate);
        if let Ok((_, parent_dir, target)) = verified_elevated_target(path, "untrusted")
            && let (Ok(pm), Ok(tm)) = (parent_dir.metadata(), target.metadata())
            && tm.is_dir()
            && pm.dev() == tm.dev()
        {
            return path.to_path_buf();
        }
    }
    panic!("no trusted root-owned non-mount directory found");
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
    assert!(
        check_mounts(
            target,
            100,
            101,
            Ok(sibling),
            "Mount points are not removed"
        )
        .is_err()
    );
    assert!(
        check_mounts(
            target,
            100,
            100,
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied")),
            "Mount points are not removed",
        )
        .is_err()
    );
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
fn removable_rejects_live_mount_inner_bind_mount_and_unreadable_mountinfo() {
    let proc_path = Path::new("/proc");
    let proc_seen = Seen::of(proc_path).unwrap();
    let err = removable(proc_path, proc_seen).unwrap_err();
    assert!(
        err.to_string().contains("Mount points are not removed"),
        "{err}"
    );

    let dir = trusted_non_mount_dir();
    let seen = Seen::of(&dir).unwrap();
    assert_eq!(
        removable_with(&dir, seen, || Ok(CLEAN_MOUNTS.to_vec())).unwrap(),
        dir
    );

    let bind_inside = format!(
        "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
         22 21 8:1 /other {}/mnt rw - ext4 /dev/sda1 rw\n",
        dir.display()
    );
    let inside_err = removable_with(&dir, seen, || Ok(bind_inside.into_bytes())).unwrap_err();
    assert!(
        inside_err
            .to_string()
            .contains("Contains a mounted filesystem"),
        "{inside_err}"
    );

    let unreadable = removable_with(&dir, seen, || {
        Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"))
    });
    assert!(unreadable.is_err());
}

#[test]
fn verified_elevated_chown_target_enforces_mounts_and_subtree_when_recursive() {
    let proc_path = Path::new("/proc");
    assert_eq!(
        verified_elevated_chown_target(proc_path, false).unwrap(),
        proc_path
    );
    let err = verified_elevated_chown_target(proc_path, true).unwrap_err();
    assert!(
        err.to_string()
            .contains("Mount points are not modified recursively"),
        "{err}"
    );

    let dir = trusted_non_mount_dir();
    let bind_inside = format!(
        "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
         22 21 8:1 /other {}/mnt rw - ext4 /dev/sda1 rw\n",
        dir.display()
    );
    let accept = SubtreePolicy {
        is_trusted_dir: &|_| true,
        is_trusted_entry: &|_| true,
        child_dev: &MetadataExt::dev,
    };
    let inside_err =
        verified_elevated_chown_target_with(&dir, true, || Ok(bind_inside.into_bytes()), &accept)
            .unwrap_err();
    assert!(
        inside_err
            .to_string()
            .contains("Contains a mounted filesystem"),
        "{inside_err}"
    );
    assert!(
        verified_elevated_chown_target_with(
            &dir,
            true,
            || Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied")),
            &accept,
        )
        .is_err()
    );

    let reject_dirs = SubtreePolicy {
        is_trusted_dir: &|_| false,
        is_trusted_entry: &|_| true,
        child_dev: &MetadataExt::dev,
    };
    let subtree_err =
        verified_elevated_chown_target_with(&dir, true, || Ok(CLEAN_MOUNTS.to_vec()), &reject_dirs)
            .unwrap_err();
    assert!(
        subtree_err
            .to_string()
            .contains("mutable or non-root directory"),
        "{subtree_err}"
    );
}
