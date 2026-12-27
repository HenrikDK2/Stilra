use super::*;

fn populated() -> TileCache<usize> {
    let mut cache = TileCache::default();
    cache.resize(512, usize::MAX);
    for key in 0usize..512 {
        let width = 1 + key % 17;
        let tile = (!key.is_multiple_of(3)).then(|| Tile {
            pixels: vec![key as u32; width].into_boxed_slice(),
            size: (width, 1),
            source_pixels: width,
        });
        cache.insert(key, tile);
    }
    cache
}

fn check(cache: &mut TileCache<usize>, count: usize, bytes: usize) {
    let mut expected = TileCache::default();
    expected.resize(512, usize::MAX);
    let mut order: Vec<_> = cache
        .entries
        .iter()
        .map(|(&key, entry)| (entry.used, key, entry.tile.as_ref().map(|tile| tile.size)))
        .collect();
    order.sort_unstable();
    for (_, key, size) in order {
        expected.insert(
            key,
            size.map(|(w, h)| Tile {
                size: (w, h),
                pixels: vec![0; w * h].into_boxed_slice(),
                source_pixels: w * h,
            }),
        );
    }
    stilra_sys::opt::with_opt("tile-bulk-trim", false, || expected.resize(count, bytes));
    stilra_sys::opt::with_opt("tile-bulk-trim", true, || cache.resize(count, bytes));
    assert_eq!(cache.entries.len(), expected.entries.len());
    assert!(
        cache
            .entries
            .keys()
            .all(|key| expected.entries.contains_key(key))
    );
    assert_eq!(cache.bytes, expected.bytes);
}

#[test]
fn count_shrink_inspects_each_entry_once() {
    let mut old = populated();
    stilra_sys::opt::with_opt("tile-bulk-trim", false, || old.resize(128, usize::MAX));
    assert_eq!(old.inspections, 123_072);
    let mut cache = populated();
    check(&mut cache, 128, usize::MAX);
    assert_eq!(cache.inspections, 512);
}

#[test]
fn bulk_trim_preserves_reverse_touches_and_byte_cap() {
    let mut cache = populated();
    for key in (0..512).rev().step_by(2) {
        assert!(cache.touch(key));
    }
    check(&mut cache, 384, 1024);
    check(&mut cache, 0, 0);
}

#[test]
fn trim_after_mark_preserves_miss_recency_and_replacements() {
    let mut cache = populated();
    let mark = cache.recency();
    for key in 50..150 {
        assert!(cache.touch(key));
    }
    cache.keep_touched_tiles(mark);
    cache.insert(30, None);
    check(&mut cache, 32, 8000);
    assert!(cache.touch(30));
}

#[test]
fn byte_shrink_inspects_once_and_oversize_keeps_hot_tiles() {
    let mut cache = populated();
    check(&mut cache, 512, 256);
    assert_eq!(cache.inspections, 512);
    let before = (cache.bytes, cache.recency(), cache.entries.len());
    cache.insert(
        999,
        Some(Tile {
            pixels: vec![0; 65].into_boxed_slice(),
            size: (65, 1),
            source_pixels: 65,
        }),
    );
    assert_eq!(before, (cache.bytes, cache.recency(), cache.entries.len()));
    assert!(cache.get(511).is_some());
}

#[test]
fn oversize_replacement_invalidates_both_hits_and_misses() {
    let mut cache = TileCache::default();
    cache.resize(3, 8);
    let tile = |width| {
        Some(Tile {
            pixels: vec![0; width].into_boxed_slice(),
            size: (width, 1),
            source_pixels: width,
        })
    };
    cache.insert(0, tile(1));
    cache.insert(1, tile(1));
    cache.insert(2, None);
    for key in [1, 2] {
        assert!(cache.touch(key));
        cache.insert(key, tile(3));
        assert!(!cache.touch(key));
        assert_eq!(cache.retained_bytes(), 4);
        assert!(cache.get(0).is_some());
    }
}
