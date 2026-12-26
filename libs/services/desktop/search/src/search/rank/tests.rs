use super::*;

#[test]
fn versioned_program_names_keep_their_extension() {
    for (query, file) in [
        ("bsglauncher.exe", "bsglauncher.15.2.0.4683.exe"),
        ("example.appimage", "example-v1.2.appimage"),
    ] {
        let query = Query::new(query);
        assert!(matches!(query.file(file), Some(Quality::Prefix)));
        assert!(matches!(query.file(query.text), Some(Quality::Exact)));
    }
    let query = Query::new("bsglauncher.exe");
    for name in [
        "bsglauncher.docs.exe",
        "bsglauncher.15.2.exe.txt",
        "bsglauncher-helper.exe",
    ] {
        assert!(query.file(name).is_none());
    }
    assert!(
        Query::new("invoice.pdf")
            .file("invoice.15.2.1.pdf")
            .is_none()
    );
}

#[test]
fn crowded_prefix_keeps_a_file_without_displacing_the_leading_folder() {
    let scores = Scores::default();
    for index in [0, 5, 12] {
        let mut ranked = Ranked::new(8, &scores);
        let dir = Path::new("/home/test");
        let parent = || Parent::new(dir, &scores);
        for i in 0..=12 {
            if i == index {
                ranked.consider(Quality::Prefix, parent, false, || {
                    dir.join("nvforever-launcher")
                });
            } else {
                ranked.consider(Quality::Prefix, parent, true, || {
                    dir.join(format!("nvforever-{i}"))
                });
            }
        }
        let paths: Vec<_> = ranked.paths().collect();
        assert_eq!(paths.len(), 8);
        assert!(paths[0].directory);
        assert!(paths[2].path.ends_with("nvforever-launcher"));
        assert_eq!(paths.iter().filter(|item| !item.directory).count(), 1);
    }
}
