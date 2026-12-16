//! prune-targets over throwaway worktree directories.

use super::*;

fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("stilra-dev-prune-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join(".target/debug/build/wm/abc/out")).unwrap();
    fs::create_dir_all(root.join(".target/dev-env")).unwrap();
    fs::write(
        root.join(".target/debug/build/wm/abc/out/bin"),
        vec![0u8; 4096],
    )
    .unwrap();
    fs::write(root.join(".target/debug/.cargo-lock"), "").unwrap();
    fs::write(root.join(".target/debug/stilra"), vec![0u8; 100]).unwrap();
    fs::write(root.join(".target/dev-env/profile.sh"), "env").unwrap();
    root
}

#[test]
fn recent_output_is_kept() {
    let root = scratch("recent");

    assert_eq!(
        prune(&root, Duration::from_secs(3600), false),
        Err("recently active")
    );
    assert!(root.join(".target/debug/build").exists());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn idle_output_is_deleted_but_environment_kept() {
    let root = scratch("idle");

    assert_eq!(prune(&root, Duration::ZERO, true), Ok(4196));
    assert!(
        root.join(".target/debug/build").exists(),
        "dry run deletes nothing"
    );
    assert_eq!(prune(&root, Duration::ZERO, false), Ok(4196));
    assert!(!root.join(".target/debug/build").exists());
    assert!(!root.join(".target/debug/stilra").exists());
    assert!(root.join(".target/debug/.cargo-lock").exists());
    assert!(root.join(".target/dev-env/profile.sh").exists());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn busy_profile_is_skipped() {
    let root = scratch("busy");
    let lock = File::open(root.join(".target/debug/.cargo-lock")).unwrap();
    lock.lock().unwrap();

    assert_eq!(prune(&root, Duration::ZERO, false), Err("busy"));
    assert!(root.join(".target/debug/build").exists());
    let _ = fs::remove_dir_all(root);
}
