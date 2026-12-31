#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use std::{
    collections::HashMap,
    ffi::OsString,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
};

use super::{load_cache, save_cache};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "stilra-fsize-cache-{label}-{}-{}",
        std::process::id(),
        stilra_sys::time::monotonic_ns()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn cache_roundtrips_with_private_permissions_and_rejects_hostile_files() {
    let root = temp_dir("hostile");
    let file = root.join("folder-sizes.bin");

    let mut entries = HashMap::new();
    entries.insert(OsString::from("sub"), (42u64, Some(99)));
    save_cache(&file, &vec![(PathBuf::from("/work"), entries)]).unwrap();

    let mode = fs::symlink_metadata(&file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);

    let loaded = load_cache(&file).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(
        loaded[0].1.get(&OsString::from("sub")),
        Some(&(42, Some(99)))
    );

    // 1. Corrupt magic.
    let corrupt = root.join("corrupt.bin");
    fs::write(&corrupt, b"BADMAGIC\x00\x00\x00\x00").unwrap();
    assert!(load_cache(&corrupt).is_none());

    // 2. Truncated valid header.
    let truncated = root.join("truncated.bin");
    let mut payload = b"STFSIZ01".to_vec();
    payload.extend_from_slice(&1u32.to_le_bytes());
    payload.extend_from_slice(&10u32.to_le_bytes());
    fs::write(&truncated, &payload).unwrap();
    assert!(load_cache(&truncated).is_none());

    // 3. Symlinked cache file must be rejected (O_NOFOLLOW).
    let link = root.join("link.bin");
    symlink(&file, &link).unwrap();
    assert!(load_cache(&link).is_none());

    // 4. Oversized (> 2 MiB) cache file must be rejected.
    let huge = root.join("huge.bin");
    fs::write(&huge, vec![0u8; 2 * 1024 * 1024 + 16]).unwrap();
    assert!(load_cache(&huge).is_none());

    // 5. Trailing garbage after valid payload must be rejected.
    let mut trailing = fs::read(&file).unwrap();
    trailing.push(0x42);
    let trail_path = root.join("trailing.bin");
    fs::write(&trail_path, &trailing).unwrap();
    assert!(load_cache(&trail_path).is_none());

    // 6. "." and ".." child entry names must be rejected.
    for dot in [b"." as &[u8], b".."] {
        let mut bad = b"STFSIZ01".to_vec();
        bad.extend_from_slice(&1u32.to_le_bytes());
        bad.extend_from_slice(&5u32.to_le_bytes());
        bad.extend_from_slice(b"/work");
        bad.extend_from_slice(&1u32.to_le_bytes());
        bad.extend_from_slice(&(dot.len() as u32).to_le_bytes());
        bad.extend_from_slice(dot);
        bad.extend_from_slice(&10u64.to_le_bytes());
        bad.push(0);
        bad.extend_from_slice(&0i64.to_le_bytes());

        let bad_path = root.join(format!("dot-{}.bin", dot.len()));
        fs::write(&bad_path, &bad).unwrap();
        assert!(load_cache(&bad_path).is_none());
    }

    let _ = fs::remove_dir_all(&root);
}
