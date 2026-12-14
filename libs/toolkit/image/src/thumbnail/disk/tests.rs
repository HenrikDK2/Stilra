use super::{DiskCache, Key, MAX_INDEX_BYTES, Tile};
use std::{fs, os::unix::fs::symlink, path::Path};
use stilra_os::file_tree::Stage;

fn store_tile(root: &Path) -> Key {
    let key = Key(0x5c1234);
    let tile = Tile {
        size: (1, 1),
        pixels: Box::new([0xffff0000]),
        source_pixels: 1,
    };
    let mut cache = DiskCache::open(root.to_path_buf()).unwrap();
    cache.insert(key, &tile, 1024).unwrap();
    cache.flush().unwrap();
    key
}

#[test]
fn linked_thumbnail_index_preserves_cached_tiles() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".tile-index-").unwrap();
    let root = stage.path().join("cache");
    let key = store_tile(&root);
    let source = stage.path().join("index-source");
    fs::rename(root.join("index"), &source).unwrap();
    symlink(&source, root.join("index")).unwrap();

    let mut cache = DiskCache::open(root).unwrap();
    assert!(!cache.dirty);
    assert_eq!(cache.index.len(), 1);
    assert_eq!(&*cache.get(key, (1, 1)).unwrap().pixels, &[0xffff0000]);
}

#[test]
fn oversized_thumbnail_index_is_rebuilt_from_existing_tiles() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".tile-index-").unwrap();
    let root = stage.path().join("cache");
    let key = store_tile(&root);
    fs::OpenOptions::new()
        .write(true)
        .open(root.join("index"))
        .unwrap()
        .set_len(MAX_INDEX_BYTES + 1)
        .unwrap();

    let mut cache = DiskCache::open(root.clone()).unwrap();
    assert!(cache.dirty);
    assert_eq!(cache.index.len(), 1);
    assert!(cache.get(key, (1, 1)).is_some());
    cache.flush().unwrap();
    assert!(fs::metadata(root.join("index")).unwrap().len() < MAX_INDEX_BYTES);
}
