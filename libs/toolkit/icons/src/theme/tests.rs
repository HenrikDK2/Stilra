use super::{Entry, Theme, directory};

#[test]
fn theme_indexes_follow_links_and_enforce_the_byte_limit() {
    use std::{fs, os::unix::fs::symlink};
    use stilra_os::file_tree::Stage;

    let stage = Stage::with_prefix(&std::env::temp_dir(), ".icon-index-").unwrap();
    let root = stage.path().join("theme");
    fs::create_dir(&root).unwrap();
    let source = stage.path().join("index-source");
    let mut text = b"[Icon Theme]\nDirectories=16/apps\n[16/apps]\nSize=16\n#".to_vec();
    text.resize(super::MAX_INDEX_BYTES as usize, b' ');
    fs::write(&source, text).unwrap();
    symlink(&source, root.join("index.theme")).unwrap();
    let dirs = [stage.path().to_path_buf()];

    let theme = Theme::load("theme", &dirs).unwrap();
    assert_eq!(theme.directories[0].path, "16/apps");

    fs::OpenOptions::new()
        .write(true)
        .open(&source)
        .unwrap()
        .set_len(super::MAX_INDEX_BYTES + 1)
        .unwrap();
    assert!(Theme::load("theme", &dirs).is_none());

    let other = stage.path().join("other");
    fs::create_dir_all(other.join("theme")).unwrap();
    fs::write(other.join("theme/index.theme"), "[Icon Theme]\n").unwrap();
    assert!(Theme::load("theme", &[dirs[0].clone(), other]).is_some());
}

#[test]
fn index_theme_cannot_point_outside_the_theme() {
    use stilra_os::file_tree::Stage;

    let stage = Stage::with_prefix(&std::env::temp_dir(), ".icon-evil-").unwrap();
    let base = stage.path().to_path_buf();
    let root = base.join("evil");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("index.theme"),
        "[Icon Theme]\nInherits=../x,/etc,good\nDirectories=/abs,../up,16x16/apps\n\n\
         [/abs]\nSize=16\n[../up]\nSize=16\n[16x16/apps]\nSize=16\n",
    )
    .unwrap();

    let theme = Theme::load("evil", std::slice::from_ref(&base)).unwrap();

    assert_eq!(theme.inherits, ["good"]);
    let paths: Vec<_> = theme.directories.iter().map(|d| d.path.as_str()).collect();
    assert_eq!(paths, ["16x16/apps"]);
}

#[test]
fn distance_handles_large_theme_metrics() {
    let entry = Entry {
        size: Some(u32::MAX),
        scale: Some(2),
        ..Entry::default()
    };

    let directory = directory("large/apps", &entry);

    assert_eq!(directory.distance(u32::MAX, 2), 0);
    assert_eq!(directory.distance(32, 1), u32::MAX);
}
