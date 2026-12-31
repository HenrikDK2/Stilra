#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use super::*;

#[test]
fn table_offset_overflow_is_not_a_panic() {
    let words = [MAGIC, u32::MAX - 40, 1, 12];
    let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    let path = std::env::temp_dir().join(format!("stilra-xcursor-{}", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len((1 << 32) + 64)
        .unwrap();
    let file = File::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();

    assert!(read_image(&file, 24).is_none());
}

#[test]
fn rejects_path_traversal_components() {
    assert!(!is_safe_component(""));
    assert!(!is_safe_component("."));
    assert!(!is_safe_component(".."));
    assert!(!is_safe_component("../escape"));
    assert!(!is_safe_component("a/b"));
    assert!(!is_safe_component("/abs"));
    assert!(!is_safe_component("a\\b"));
    assert!(!is_safe_component("bad\0name"));
    assert!(is_safe_component("Sunity-cursors"));
}

#[test]
fn index_read_caps_oversized_files_and_filters_traversal() {
    let dir = std::env::temp_dir().join(format!("stilra-xcursor-idx-{}", std::process::id()));
    let theme_dir = dir.join("custom");
    std::fs::create_dir_all(&theme_dir).unwrap();

    let mut content = String::from("[Icon Theme]\nInherits=../escape, /abs, valid-parent\n");
    content.push_str(&"x".repeat(MAX_INDEX_BYTES + 1024));
    content.push_str("\nInherits=past-cap\n");
    std::fs::write(theme_dir.join("index.theme"), &content).unwrap();

    let theme = Theme::new("custom", 24, vec![dir.clone()]);
    assert_eq!(theme.inherits("custom"), vec!["valid-parent"]);
    assert!(theme.inherits("../custom").is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}
