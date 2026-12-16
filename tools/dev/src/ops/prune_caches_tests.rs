//! prune-caches over throwaway cache directories.

use super::*;

/// A key directory with one file, both dated `age` before now.
fn key(cache: &Path, name: &str, age: Duration) -> PathBuf {
    let dir = cache.join(name).join("ab");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("entry");
    fs::write(&file, vec![0u8; 1000]).unwrap();
    let when = SystemTime::now() - age;

    for path in [&file, &dir, &cache.join(name)] {
        fs::File::open(path).unwrap().set_modified(when).unwrap();
    }

    cache.join(name)
}

fn scratch(name: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("stilra-dev-caches-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    root
}

#[test]
fn newest_key_and_recent_keys_are_kept() {
    let root = scratch("kept");
    let day = Duration::from_secs(86_400);
    let mesa = root.join("mesa");
    key(&mesa, "current", Duration::from_secs(60));
    key(&mesa, "yesterday", Duration::from_secs(3600 * 5));
    key(&mesa, "old-update", day * 9);

    let removed = prune(&root, Duration::from_secs(3600 * 24), true);

    assert_eq!(removed.len(), 1);
    assert!(removed[0].0.ends_with("old-update"));
    assert!(mesa.join("old-update").exists(), "dry run deletes nothing");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn stale_keys_are_deleted_and_newest_survives_idle() {
    let root = scratch("stale");
    let fonts = root.join("fontconfig");
    key(&fonts, "live", Duration::from_secs(7200));
    key(&fonts, "gone", Duration::from_secs(86_400 * 3));

    let removed = prune(&root, Duration::ZERO, false);

    assert_eq!(removed.len(), 1);
    assert!(fonts.join("live").exists(), "newest key is always kept");
    assert!(!fonts.join("gone").exists());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn missing_caches_are_a_no_op() {
    let root = scratch("missing");

    assert!(prune(&root, Duration::ZERO, false).is_empty());
}
