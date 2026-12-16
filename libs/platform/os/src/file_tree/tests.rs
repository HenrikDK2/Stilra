use super::*;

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
    let text: String = points
        .iter()
        .map(|point| format!("21 1 8:1 / {point} rw - ext4 /dev/sda1 rw\n"))
        .collect();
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
