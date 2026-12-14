use super::Root;
use std::fs;
use stilra_os::file_tree::Stage;

#[test]
fn directory_prefixes_are_cached_without_probing_missing_descendants() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".icon-root-").unwrap();
    fs::create_dir_all(stage.path().join("shared/scaled/16/apps")).unwrap();
    let mut root = Root::open(stage.path().to_path_buf());

    assert!(root.has_directory("shared/scaled/16/apps"));
    for prefix in [
        "shared",
        "shared/scaled",
        "shared/scaled/16",
        "shared/scaled/16/apps",
    ] {
        assert_eq!(root.present.get(prefix), Some(&true));
    }

    assert!(!root.has_directory("shared/missing/16/apps"));
    assert_eq!(root.present.get("shared/missing"), Some(&false));
    assert!(!root.present.contains_key("shared/missing/16"));

    fs::create_dir_all(stage.path().join("shared/missing/16/mimetypes")).unwrap();
    assert!(!root.has_directory("shared/missing/16/mimetypes"));
    assert!(root.has_directory("shared/scaled/16/apps"));
}
