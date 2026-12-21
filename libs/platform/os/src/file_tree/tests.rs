use super::*;
use std::fmt::Write as _;

#[test]
fn preserved_stage_keeps_its_contents_after_ownership_is_released() {
    let area = Stage::with_prefix(&std::env::temp_dir(), ".preserved-stage-").unwrap();
    let stage = Stage::beside(&area.path().join("output")).unwrap();
    fs::write(stage.path().join("retained"), b"recovery data").unwrap();
    let expected = stage.path().to_path_buf();

    let recovery = stage.preserve();

    assert_eq!(recovery, expected);
    assert_eq!(
        fs::read(recovery.join("retained")).unwrap(),
        b"recovery data"
    );
}

#[test]
fn cancelled_move_restores_the_original_entry() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".move-test-").unwrap();
    let source = stage.path().join("notes");
    fs::write(&source, b"fixture").unwrap();
    let result = Stage::retire_after_copy(&source, |held| {
        assert!(!entry_exists(&source)?);
        assert_eq!(fs::read(held)?, b"fixture");
        Err(io::ErrorKind::Interrupted.into())
    });
    assert_eq!(result.err().unwrap().kind(), io::ErrorKind::Interrupted);
    assert_eq!(fs::read(source).unwrap(), b"fixture");
    assert_eq!(fs::read_dir(stage.path()).unwrap().count(), 1);
}

#[test]
fn staged_copy_preserves_contents_links_and_normal_permissions() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".copy-test-").unwrap();
    let source = stage.path().join("source");
    let destination = stage.path().join("destination");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("file"), b"fixture").unwrap();
    fs::set_permissions(source.join("file"), fs::Permissions::from_mode(0o6751)).unwrap();
    symlink("file", source.join("link")).unwrap();

    copy(&source, &destination, &CopyOptions::default(), &|_| Ok(())).unwrap();

    assert_eq!(fs::read(destination.join("file")).unwrap(), b"fixture");
    assert_eq!(
        fs::read_link(destination.join("link")).unwrap(),
        Path::new("file")
    );
    assert_eq!(
        destination.join("file").metadata().unwrap().mode() & 0o7777,
        0o751
    );
}

#[test]
fn opened_source_must_match_the_selected_entry() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".copy-identity-").unwrap();
    let first = stage.path().join("first");
    let second = stage.path().join("second");
    fs::write(&first, b"first").unwrap();
    fs::write(&second, b"second").unwrap();
    let expected = first.symlink_metadata().unwrap();
    assert!(check_identity(&expected, &File::open(&first).unwrap()).is_ok());
    assert!(check_identity(&expected, &File::open(&second).unwrap()).is_err());
}

fn table(points: &[&str]) -> Vec<crate::mountinfo::Mount> {
    let text: String = points.iter().fold(String::new(), |mut out, point| {
        let _ = writeln!(out, "21 1 8:1 / {point} rw - ext4 /dev/sda1 rw");
        out
    });
    crate::mountinfo::parse(text.as_bytes()).collect()
}

#[test]
fn mount_points_inside_a_tree_are_found_but_its_own_root_and_siblings_are_not() {
    let mounts = table(&["/", "/home/me/tree", "/home/me/tree2", "/home/me/tree/usb"]);
    let root = Path::new("/home/me/tree");
    assert_eq!(
        mount_inside(&mounts, root),
        Some(Path::new("/home/me/tree/usb"))
    );
    assert_eq!(mount_inside(&mounts[..3], root), None);
    assert!(crosses_device(7, 8));
    assert!(!crosses_device(7, 7));
}

#[test]
fn refuse_mounts_fails_closed_on_unreadable_or_empty_mountinfo() {
    let area = Stage::with_prefix(&std::env::temp_dir(), ".refuse-mounts-").unwrap();
    let tree = area.path().join("tree");
    fs::create_dir(&tree).unwrap();
    let canonical = fs::canonicalize(&tree).unwrap();

    let read_err = remove::refuse_mounts_in(
        &tree,
        Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied")),
    );
    assert!(read_err.is_err());

    let empty_err = remove::refuse_mounts_in(&tree, Ok(Vec::new()));
    assert!(empty_err.is_err());

    let malformed_err =
        remove::refuse_mounts_in(&tree, Ok(b"not valid mountinfo\ngarbage\n".to_vec()));
    assert!(malformed_err.is_err());

    let bind = format!(
        "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
         22 21 8:1 /other {}/mnt rw - ext4 /dev/sda1 rw\n",
        canonical.display()
    );
    let inside_err = remove::refuse_mounts_in(&tree, Ok(bind.as_bytes().to_vec()));
    assert!(inside_err.is_err());

    // Relative path to the same directory must canonicalize and still reject inner mounts.
    let cwd = std::env::current_dir().unwrap();
    let mut relative = PathBuf::new();
    for component in cwd.components() {
        if matches!(component, std::path::Component::Normal(_)) {
            relative.push("..");
        }
    }
    relative.push(canonical.strip_prefix("/").unwrap());
    assert!(!relative.is_absolute());
    assert!(remove::refuse_mounts_in(&relative, Ok(bind.into_bytes())).is_err());

    let clean = b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n".to_vec();
    assert!(remove::refuse_mounts_in(&tree, Ok(clean.clone())).is_ok());
    assert!(remove::refuse_mounts_in(&relative, Ok(clean)).is_ok());
}

#[test]
fn removal_deletes_a_plain_tree_and_never_follows_links() {
    let area = Stage::with_prefix(&std::env::temp_dir(), ".remove-test-").unwrap();
    let outside = area.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), b"x").unwrap();
    let tree = area.path().join("tree");
    fs::create_dir_all(tree.join("a/b")).unwrap();
    fs::write(tree.join("a/b/file"), b"x").unwrap();
    symlink(&outside, tree.join("link")).unwrap();
    remove(&tree).unwrap();
    assert!(!entry_exists(&tree).unwrap());
    assert!(outside.join("keep").exists());
}

#[test]
fn bind_mounted_content_survives_removal() {
    let area = Stage::with_prefix(&std::env::temp_dir(), ".mount-test-").unwrap();
    let shared = area.path().join("shared");
    let tree = area.path().join("tree");
    fs::create_dir_all(&shared).unwrap();
    fs::create_dir_all(tree.join("mnt")).unwrap();
    fs::write(shared.join("precious"), b"x").unwrap();
    let mounted = std::process::Command::new("mount")
        .arg("--bind")
        .arg(&shared)
        .arg(tree.join("mnt"))
        .status()
        .is_ok_and(|status| status.success());
    if !mounted {
        eprintln!("skipped: bind mounts need privileges");
        return;
    }
    let result = remove(&tree);
    let _ = std::process::Command::new("umount")
        .arg(tree.join("mnt"))
        .status();
    assert!(result.is_err());
    assert!(shared.join("precious").exists());
}

fn acl(entries: &[(u16, u16, u32)]) -> Vec<u8> {
    let mut bytes = 2u32.to_le_bytes().to_vec();
    for (tag, permission, id) in entries {
        bytes.extend(tag.to_le_bytes());
        bytes.extend(permission.to_le_bytes());
        bytes.extend(id.to_le_bytes());
    }
    bytes
}

const ENTRIES: [(u16, u16, u32); 5] = [
    (1, 6, u32::MAX),
    (2, 7, 4242),
    (4, 4, u32::MAX),
    (0x10, 7, u32::MAX),
    (0x20, 0, u32::MAX),
];

#[test]
fn lost_acl_gives_the_group_its_own_bits_not_the_mask() {
    // `ls` shows the mask (rwx) as group bits; the owning group only has r--.
    assert_eq!(acl_group_mode(0o670, &acl(&ENTRIES)), Some(0o640));
    assert_eq!(acl_group_mode(0o670, b"junk"), None);
    assert_eq!(acl_group_mode(0o670, &acl(&ENTRIES[..2])), None);
}

#[test]
fn copy_keeps_user_attributes_and_acls_where_supported() {
    let area = Stage::with_prefix(&std::env::temp_dir(), ".attr-test-").unwrap();
    let source = area.path().join("source");
    fs::write(&source, b"x").unwrap();
    let file = File::open(&source).unwrap();
    let user = std::ffi::OsStr::new("user.stilra");
    let access = std::ffi::OsStr::new(stilra_sys_net::xattr::ACL_ACCESS);
    let has_user = stilra_sys_net::xattr::set(&file, user, b"tag").is_ok();
    let blob = acl(&ENTRIES);
    let has_acl = stilra_sys_net::xattr::set(&file, access, &blob).is_ok();
    if !has_user && !has_acl {
        eprintln!("skipped: no extended attributes here");
        return;
    }
    let destination = area.path().join("destination");
    copy(&source, &destination, &CopyOptions::default(), &|_| Ok(())).unwrap();
    let copied = File::open(&destination).unwrap();
    if has_user {
        assert_eq!(stilra_sys_net::xattr::get(&copied, user).unwrap(), b"tag");
    }
    if has_acl {
        assert_eq!(stilra_sys_net::xattr::get(&copied, access).unwrap(), blob);
    }
}

#[test]
fn copy_keeps_user_attributes_of_a_read_only_file() {
    let area = Stage::with_prefix(&std::env::temp_dir(), ".attr-read-only-").unwrap();
    let source = area.path().join("source");
    fs::write(&source, b"x").unwrap();
    let user = std::ffi::OsStr::new("user.stilra");
    if stilra_sys_net::xattr::set(&File::open(&source).unwrap(), user, b"tag").is_err() {
        eprintln!("skipped: no extended attributes here");
        return;
    }
    fs::set_permissions(&source, fs::Permissions::from_mode(0o444)).unwrap();
    let destination = area.path().join("destination");
    copy(&source, &destination, &CopyOptions::default(), &|_| Ok(())).unwrap();
    let copied = File::open(&destination).unwrap();
    assert_eq!(copied.metadata().unwrap().mode() & 0o777, 0o444);
    assert_eq!(stilra_sys_net::xattr::get(&copied, user).unwrap(), b"tag");
}

#[test]
fn make_directories_writable_never_chmods_symlink_target() {
    let area = Stage::with_prefix(&std::env::temp_dir(), ".chmod-link-").unwrap();
    let outside = area.path().join("outside");
    let tree = area.path().join("tree");
    fs::create_dir(&outside).unwrap();
    fs::create_dir(&tree).unwrap();
    fs::set_permissions(&outside, fs::Permissions::from_mode(0o500)).unwrap();
    symlink(&outside, tree.join("escape")).unwrap();

    make_directories_writable(&tree);

    let mode = outside.symlink_metadata().unwrap().mode() & 0o777;
    fs::set_permissions(&outside, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        mode, 0o500,
        "symlink target directory permissions must never be modified"
    );
}

#[test]
fn stage_cleanup_removes_unreadable_nested_directory() {
    let area = Stage::with_prefix(&std::env::temp_dir(), ".stage-unreadable-").unwrap();
    let stage = Stage::with_prefix(area.path(), ".inner-").unwrap();
    let locked = stage.path().join("locked");
    fs::create_dir(&locked).unwrap();
    fs::write(locked.join("payload"), b"data").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let stage_path = stage.path().to_path_buf();

    stage.cleanup().unwrap();
    assert!(!entry_exists(&stage_path).unwrap());
}

#[test]
fn make_directories_writable_never_crosses_device_boundary() {
    let area = Stage::with_prefix(&std::env::temp_dir(), ".chmod-dev-").unwrap();
    let mounted = area.path().join("mounted");
    fs::create_dir(&mounted).unwrap();
    fs::set_permissions(&mounted, fs::Permissions::from_mode(0o500)).unwrap();
    let other_dev = mounted.symlink_metadata().unwrap().dev().wrapping_add(1);

    make_directories_writable_on_device(&mounted, other_dev);

    let mode = mounted.symlink_metadata().unwrap().mode() & 0o777;
    fs::set_permissions(&mounted, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        mode, 0o500,
        "directory on a different device must never be chmodded"
    );
}
