use super::*;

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
