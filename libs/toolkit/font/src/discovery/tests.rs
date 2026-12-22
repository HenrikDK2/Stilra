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
