use super::*;

#[test]
fn backports_follow_the_snapshot_lines_only() {
    let dir = std::env::temp_dir().join(format!("cloud-packages-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("sources.list");
    fs::write(
        &file,
        "deb http://snapshot.debian.org/archive/debian/20260101T000000Z trixie main\n\
         deb http://snapshot.debian.org/archive/debian/20260101T000000Z trixie main\n\
         deb http://deb.debian.org/debian trixie main\n\
         deb http://snapshot.debian.org/archive/debian/20260101T000000Z trixie-updates main\n",
    )
    .unwrap();

    assert_eq!(
        backports_list(&[file]),
        ["deb http://snapshot.debian.org/archive/debian/20260101T000000Z trixie-backports main"]
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_key_depends_on_the_mode_and_package_list() {
    assert_ne!(key("native", NATIVE, &[]), key("guest", GUEST, &[]));
    assert_eq!(key("native", NATIVE, &[]).len(), 20);
}
