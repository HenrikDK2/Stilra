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

#[test]
fn expired_lookup_reopens_a_replaced_gtk_index_before_listing() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".icon-replaced-").unwrap();
    let path = stage.path().join("test");
    fs::create_dir_all(path.join("16/apps")).unwrap();
    let cache = path.join("icon-theme.cache");
    let mut bytes = vec![0; 24];
    bytes[..2].copy_from_slice(&1u16.to_be_bytes());
    for (offset, value) in [(4, 12u32), (8, 20), (12, 1), (16, u32::MAX)] {
        bytes[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
    }
    fs::write(&cache, bytes).unwrap();
    let mut root = Root::open(path.clone());
    assert!(root.cache().unwrap().find("added").unwrap().is_empty());
    fs::write(path.join("16/apps/added.svg"), "<svg/>").unwrap();
    fs::remove_file(cache).unwrap();
    root.checked -= crate::MISS_TTL;
    assert!(root.cache().is_none());
    assert!(root.has_directory("16/apps"));
}
