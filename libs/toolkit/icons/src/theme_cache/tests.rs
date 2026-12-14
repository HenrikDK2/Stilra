use super::list_entry_offset;

#[test]
fn linked_binary_cache_retains_bounded_offset_reads() {
    use std::{fs, os::unix::fs::symlink};
    use stilra_os::file_tree::Stage;

    let stage = Stage::with_prefix(&std::env::temp_dir(), ".icon-cache-").unwrap();
    let root = stage.path().join("theme");
    fs::create_dir(&root).unwrap();
    let source = stage.path().join("cache-source");
    symlink(&source, root.join(super::CACHE_FILE)).unwrap();
    let mut bytes = vec![0; 24];
    bytes[..2].copy_from_slice(&super::MAJOR_VERSION.to_be_bytes());
    bytes[4..8].copy_from_slice(&12_u32.to_be_bytes());
    bytes[8..12].copy_from_slice(&20_u32.to_be_bytes());
    bytes[12..16].copy_from_slice(&1_u32.to_be_bytes());
    bytes[16..20].copy_from_slice(&super::NO_OFFSET.to_be_bytes());
    fs::write(&source, bytes).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&source)
        .unwrap()
        .set_len(8 << 20)
        .unwrap();

    let mut cache = super::ThemeCache::open(&root).unwrap();
    assert!(cache.find("absent").unwrap().is_empty());
    assert!(cache.directory_name(0).is_none());
}

#[test]
fn cache_entry_offsets_reject_overflow() {
    assert_eq!(list_entry_offset(12, 3), Some(28));
    assert_eq!(list_entry_offset(u32::MAX - 3, 0), None);
    assert_eq!(list_entry_offset(12, u32::MAX / 4), None);
    assert_eq!(list_entry_offset(12, u32::MAX / 4 + 1), None);
}
