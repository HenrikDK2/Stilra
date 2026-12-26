use super::*;
use std::io::Write;

const NOTO: &[u8] = include_bytes!("../../tests/fixtures/NotoSans.ttf");
const INTER: &[u8] = include_bytes!("../../tests/fixtures/InterSubset.ttf");

fn families(index: &FontIndex) -> Vec<&str> {
    index
        .records
        .values()
        .map(|record| record.family.as_str())
        .collect()
}

/// The index an app keeps answers like the whole one, on a first start, from the stored
/// index and after a font changed, but holds none of the other fonts.
#[test]
fn the_index_of_an_app_knows_its_own_families_only() {
    let stage =
        stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".font-own-").unwrap();
    let roots = [stage.path().join("fonts")];
    let cache = stage.path().join("index");
    let settle = || {
        let root = fs::File::open(&roots[0]).unwrap();
        root.set_modified(UNIX_EPOCH).unwrap();
    };
    fs::create_dir(&roots[0]).unwrap();
    fs::write(roots[0].join("n.ttf"), NOTO).unwrap();
    settle();

    for _ in 0..2 {
        let index = FontIndex::scan_for(&roots, Some(&cache), &["Mine"]);
        assert_eq!(families(&index), ["Noto Sans"]);
        assert!(cache.exists());
    }

    // Two more fonts in a store, which needs no check of its files.
    let mut stored = fs::OpenOptions::new().append(true).open(&cache).unwrap();
    for family in ["Other", "Mine Variable"] {
        writeln!(
            stored,
            "F\t/nix/store/{family}.ttf\t-\t{family}\tRegular\tOld"
        )
        .unwrap();
    }
    let whole = FontIndex::scan(&roots, Some(&cache));
    let own = FontIndex::scan_for(&roots, Some(&cache), &["Mine"]);
    assert_eq!(families(&whole).len(), 3);
    assert_eq!(families(&own), ["Mine Variable", "Noto Sans"]);
    for family in ["Mine", "mine variable", "Noto Sans", "Inter"] {
        let found = own.resolve(family, "Regular");
        assert_eq!(found, whole.resolve(family, "Regular"), "{family}");
    }
    assert!(
        FontIndex::scan_for(&roots, Some(&cache), &["old"])
            .records
            .len()
            == 3
    );

    // A replaced font, then a damaged line: both read the fonts again.
    fs::write(roots[0].join("n.ttf"), INTER).unwrap();
    settle();
    let index = FontIndex::scan_for(&roots, Some(&cache), &["Mine"]);
    assert!(index.resolve("Noto Sans", "Regular").is_none());
    assert!(index.resolve("Inter", "Regular").is_some());
    fs::write(&cache, "F\tcut off").unwrap();
    let index = FontIndex::scan_for(&roots, Some(&cache), &["Mine"]);
    assert!(index.resolve("Inter", "Regular").is_some());
}

#[test]
fn both_readers_reject_a_truncated_last_record_and_retry_partial_fonts() {
    let dir =
        stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".font-copy-").unwrap();
    let roots = [dir.path().join("fonts")];
    fs::create_dir(&roots[0]).unwrap();
    let path = roots[0].join("n.ttf");
    let cache = dir.path().join("cache");
    fs::write(&path, &NOTO[..64]).unwrap();
    fs::File::open(&roots[0])
        .unwrap()
        .set_modified(UNIX_EPOCH)
        .unwrap();
    assert!(FontIndex::scan(&roots, Some(&cache)).records.is_empty());
    fs::write(&path, NOTO).unwrap();
    assert_eq!(
        families(&FontIndex::scan(&roots, Some(&cache))),
        ["Noto Sans"]
    );
    let whole = fs::read_to_string(&cache).unwrap();
    for filtered in [false, true] {
        for cut in [whole.rfind('\t').unwrap(), whole.len() - 2] {
            fs::write(&cache, &whole[..cut]).unwrap();
            let index = if filtered {
                FontIndex::scan_for(&roots, Some(&cache), &[])
            } else {
                FontIndex::scan(&roots, Some(&cache))
            };

            assert_eq!(families(&index), ["Noto Sans"]);
            assert_eq!(fs::read_to_string(&cache).unwrap(), whole);
        }
    }
}

#[test]
fn unsupported_fonts_allow_cache_reuse_and_finished_copies_are_discovered() {
    let dir =
        stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".font-mixed-").unwrap();
    let roots = [dir.path().join("fonts")];
    let cache = dir.path().join("index");
    fs::create_dir(&roots[0]).unwrap();
    // Minimal OTTO directory with one CFF table and a .notdef charstring.
    let cff = b"OTTO\0\x01\0\x10\0\0\0\0CFF \0\0\0\0\0\0\0\x1c\0\0\0\x1e\
                \x01\0\x04\x01\0\x01\x01\x01\x05Test\0\x01\x01\x01\x03\xa3\x11\
                \0\0\0\0\0\x01\x01\x01\x02\x0e";
    let unsupported = roots[0].join("unsupported.otf");
    fs::write(&unsupported, cff).unwrap();
    fs::write(roots[0].join("n.ttf"), NOTO).unwrap();
    let directory = fs::File::open(&roots[0]).unwrap();
    directory.set_modified(UNIX_EPOCH).unwrap();
    let scan = || FontIndex::scan(&roots, Some(&cache));
    let filtered = || FontIndex::scan_for(&roots, Some(&cache), &["Inter"]);
    assert_eq!(families(&scan()), ["Noto Sans"]);
    let original = fs::File::open(&cache).unwrap();
    assert_eq!(families(&filtered()), ["Noto Sans"]);
    assert_eq!(families(&scan()), ["Noto Sans"]);
    // A rescan would atomically replace the file with a different inode.
    assert_eq!(
        original.metadata().unwrap().ino(),
        cache.metadata().unwrap().ino()
    );

    let partial = roots[0].join("i.ttf");
    fs::write(&partial, &INTER[..64]).unwrap();
    directory
        .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(1))
        .unwrap();
    assert_eq!(families(&scan()), ["Noto Sans"]);
    let snapshot = Snapshot::read(&cache).unwrap();
    assert!(snapshot.is_current(&roots));
    fs::write(&partial, INTER).unwrap();
    assert!(!snapshot.is_current(&roots));
    assert!(Snapshot::read_current(&cache, &roots, |_, _| true).is_none());
    assert_eq!(families(&filtered()), ["Inter Variable", "Noto Sans"]);
    assert_eq!(families(&scan()), ["Inter Variable", "Noto Sans"]);

    // Replacing the skipped CFF data in place must also invalidate the cache.
    fs::write(&unsupported, NOTO).unwrap();
    assert!(filtered().records.contains_key(&unsupported));
    assert!(scan().records.contains_key(&unsupported));
}

#[test]
fn same_index_revalidates_held_faces() {
    let dir =
        stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".font-reload-").unwrap();
    let path = dir.path().join("n.ttf");
    fs::write(&path, NOTO).unwrap();
    let index = FontIndex::scan(&[dir.path().to_owned()], None);
    let load = |i: &FontIndex| i.load(path.to_str().unwrap(), "Regular").unwrap();
    let old = load(&index);
    let replacement = dir.path().join("replacement");
    fs::write(&replacement, INTER).unwrap();
    fs::rename(replacement, &path).unwrap();
    let new = load(&index);
    assert_ne!(old.inner.data.len(), new.inner.data.len());
    assert_eq!(
        new.inner.data.len(),
        load(&FontIndex::scan(&[dir.path().to_owned()], None))
            .inner
            .data
            .len()
    );
}
