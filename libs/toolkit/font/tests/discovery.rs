use std::{fs, time::UNIX_EPOCH};
use stilra_font::FontIndex;
const NOTO: &[u8] = include_bytes!("fixtures/NotoSans.ttf");

#[test]
fn declared_root_wins_ties_and_inode_deduplication_cold_and_warm() {
    for linked in [false, true] {
        let dir = stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".font-order-")
            .unwrap();
        let roots = ["z-user", "a-system"].map(|name| dir.path().join(name));
        for root in &roots {
            fs::create_dir(root).unwrap();
        }
        let [user, system] = roots.each_ref().map(|root| root.join("n.ttf"));
        fs::write(&user, NOTO).unwrap();
        if linked {
            fs::hard_link(&user, &system).unwrap();
        } else {
            fs::write(&system, NOTO).unwrap();
        }
        for root in &roots {
            fs::File::open(root)
                .unwrap()
                .set_modified(UNIX_EPOCH)
                .unwrap();
        }
        let cache = dir.path().join("index");
        for _ in 0..2 {
            let index = FontIndex::scan(&roots, Some(&cache));
            assert_eq!(index.resolve("Noto Sans", "Regular"), Some(user.as_path()));
            assert!(cache.exists());
        }
    }
}

#[test]
fn overwritten_font_invalidates_a_warm_index() {
    let dir =
        stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".font-write-").unwrap();
    let roots = [dir.path().join("fonts")];
    fs::create_dir(&roots[0]).unwrap();
    let path = roots[0].join("n.ttf");
    fs::write(&path, NOTO).unwrap();
    fs::File::open(&roots[0])
        .unwrap()
        .set_modified(UNIX_EPOCH)
        .unwrap();
    let cache = dir.path().join("index");
    let first = FontIndex::scan(&roots, Some(&cache));
    assert!(first.resolve("Noto Sans", "Regular").is_some() && cache.exists());
    fs::write(&path, include_bytes!("fixtures/InterSubset.ttf")).unwrap();
    let second = FontIndex::scan(&roots, Some(&cache));
    assert!(second.resolve("Noto Sans", "Regular").is_none());
}
