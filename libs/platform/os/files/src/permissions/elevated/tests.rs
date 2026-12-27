use super::*;
use crate::file_tree::Stage;

const CLEAN_MOUNTS: &[u8] = b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n";

/// Open `path` as the walk through its ancestors does, whoever owns them.
fn opened(path: &Path) -> Opened {
    let parent = open_path(path.parent().unwrap(), O_DIRECTORY).unwrap();

    (path.to_path_buf(), parent, open_path(path, 0).unwrap())
}

/// Whether the system directories belong to root here. A sandbox maps only the id of the user who
/// started it, so for anyone but root they belong to nobody.
fn sees_root() -> bool {
    ["/", "/proc"].map(|path| fs::metadata(path).unwrap().uid()) == [0, 0]
}

fn live_mounts() -> io::Result<Vec<u8>> {
    fs::read("/proc/self/mountinfo")
}

/// Refused by the first rule that applies: whose directories they are, then what is mounted.
#[test]
fn a_live_mount_is_refused_and_so_is_every_target_without_a_visible_root() {
    let proc_path = Path::new("/proc");
    let (removal, chown) = if sees_root() {
        assert_eq!(
            verified_elevated_chown_target(proc_path, false).unwrap(),
            proc_path
        );
        (
            "Mount points are not removed",
            "Mount points are not modified recursively",
        )
    } else {
        (
            "mutable or non-root ancestor",
            "mutable or non-root ancestor",
        )
    };

    let error = removable(proc_path, Seen::of(proc_path).unwrap()).unwrap_err();
    assert!(error.to_string().contains(removal), "{error}");
    let error = verified_elevated_chown_target(proc_path, true).unwrap_err();
    assert!(error.to_string().contains(chown), "{error}");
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
    let err =
        check_removal(opened(proc_path), Seen::of(proc_path).unwrap(), live_mounts).unwrap_err();
    assert!(
        err.to_string().contains("Mount points are not removed"),
        "{err}"
    );

    let stage = Stage::with_prefix(&std::env::temp_dir(), ".elevated-").unwrap();
    let dir = stage.path().join("target");
    fs::create_dir(&dir).unwrap();
    let seen = Seen::of(&dir).unwrap();
    let check = |mounts| check_removal(opened(&dir), seen, || mounts);
    assert_eq!(check(Ok(CLEAN_MOUNTS.to_vec())).unwrap(), dir);

    let bind_inside = format!(
        "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
         22 21 8:1 /other {}/mnt rw - ext4 /dev/sda1 rw\n",
        dir.display()
    );
    let inside_err = check(Ok(bind_inside.into_bytes())).unwrap_err();
    assert!(
        inside_err
            .to_string()
            .contains("Contains a mounted filesystem"),
        "{inside_err}"
    );
    assert!(check(Err(io::ErrorKind::PermissionDenied.into())).is_err());
}

#[test]
fn verified_elevated_chown_target_enforces_mounts_and_subtree_when_recursive() {
    let policy = |trusted_dirs: bool| SubtreePolicy {
        is_trusted_dir: if trusted_dirs { &|_| true } else { &|_| false },
        is_trusted_entry: &|_| true,
        child_dev: &MetadataExt::dev,
    };
    let proc_path = Path::new("/proc");
    let err = check_chown(opened(proc_path), true, live_mounts, &policy(true)).unwrap_err();
    assert!(
        err.to_string()
            .contains("Mount points are not modified recursively"),
        "{err}"
    );

    let stage = Stage::with_prefix(&std::env::temp_dir(), ".elevated-").unwrap();
    let dir = stage.path().join("target");
    fs::create_dir(&dir).unwrap();
    let check =
        |mounts, trusted_dirs| check_chown(opened(&dir), true, || mounts, &policy(trusted_dirs));
    assert_eq!(check(Ok(CLEAN_MOUNTS.to_vec()), true).unwrap(), dir);

    let bind_inside = format!(
        "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
         22 21 8:1 /other {}/mnt rw - ext4 /dev/sda1 rw\n",
        dir.display()
    );
    let inside_err = check(Ok(bind_inside.into_bytes()), true).unwrap_err();
    assert!(
        inside_err
            .to_string()
            .contains("Contains a mounted filesystem"),
        "{inside_err}"
    );
    assert!(check(Err(io::ErrorKind::PermissionDenied.into()), true).is_err());

    let subtree_err = check(Ok(CLEAN_MOUNTS.to_vec()), false).unwrap_err();
    assert!(
        subtree_err
            .to_string()
            .contains("mutable or non-root directory"),
        "{subtree_err}"
    );
}
