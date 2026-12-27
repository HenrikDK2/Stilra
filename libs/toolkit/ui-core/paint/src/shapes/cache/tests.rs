use super::*;

fn rounded(radius: i32) -> MaskKey {
    MaskKey::Rounded {
        width: 1024,
        height: 3072,
        radius,
        ring: 0,
    }
}

#[test]
fn byte_eviction_preserves_recently_used_coverage() {
    let mut cache = MaskCache::default();
    for radius in 1..=2 {
        cache.get_or_insert_with(rounded(radius), || Mask::new(1024, 3072));
    }
    cache.get_or_insert_with(rounded(1), || panic!("a cache hit must not rasterize"));
    cache.get_or_insert_with(rounded(3), || Mask::new(1024, 3072));
    assert!(cache.entries.contains_key(&rounded(1)));
    assert!(!cache.entries.contains_key(&rounded(2)));
    assert!(cache.entries.contains_key(&rounded(3)));
    assert_eq!(cache.bytes(), 6 << 20);
}

#[test]
fn zero_area_masks_cannot_bypass_the_entry_limit() {
    let mut cache = MaskCache::default();
    for radius in 0..600 {
        let key = MaskKey::Rounded {
            width: 0,
            height: 0,
            radius,
            ring: 0,
        };
        cache.get_or_insert_with(key, || Mask::new(0, 0));
        assert!(cache.entries.len() <= MAX_ENTRIES);
    }
    assert_eq!(cache.bytes(), 0);
}

#[test]
fn stacked_limit_does_not_evict_unrelated_recent_masks() {
    let mut cache = MaskCache::default();
    cache.get_or_insert_with(rounded(1), || Mask::new(1024, 3072));
    for radius in 0..30 {
        let key = MaskKey::Stacked {
            size: (32, 32),
            rows: [Rect::new(0, 0, 32, 32); 3],
            radius,
            ring: 0,
        };
        cache.get_or_insert_with(key, || Mask::new(32, 32));
        assert!(cache.stacked <= MAX_STACKED);
    }
    assert!(cache.entries.contains_key(&rounded(1)));
    assert_eq!(cache.bytes(), (3 << 20) + MAX_STACKED * 32 * 32);
}

#[test]
fn mask_hasher_distinguishes_geometry_keys() {
    use std::collections::HashSet;
    use std::hash::BuildHasher;

    let builder = BuildHasherDefault::<MaskHasher>::default();
    let hash_of = |key: MaskKey| builder.hash_one(key);

    let keys = [
        MaskKey::Corners {
            width: 100,
            height: 40,
            radius: 8,
        },
        MaskKey::Corners {
            width: 101,
            height: 40,
            radius: 8,
        },
        MaskKey::Corners {
            width: 40,
            height: 100,
            radius: 8,
        },
        MaskKey::Corners {
            width: 100,
            height: 40,
            radius: 9,
        },
        MaskKey::Rounded {
            width: 100,
            height: 40,
            radius: 8,
            ring: 0,
        },
        MaskKey::Rounded {
            width: 100,
            height: 40,
            radius: 8,
            ring: 1,
        },
        MaskKey::Stacked {
            size: (64, 96),
            rows: [Rect::new(0, 0, 64, 32); 3],
            radius: 8,
            ring: 0,
        },
        MaskKey::Stacked {
            size: (96, 64),
            rows: [Rect::new(0, 0, 64, 32); 3],
            radius: 8,
            ring: 0,
        },
        MaskKey::Arc {
            size: 24,
            width: 3,
            percent: 50,
        },
        MaskKey::Arc {
            size: 24,
            width: 3,
            percent: 51,
        },
    ];
    let hashes: HashSet<u64> = keys.into_iter().map(hash_of).collect();
    assert_eq!(hashes.len(), keys.len());
}
