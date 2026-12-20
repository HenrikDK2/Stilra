use super::*;

#[test]
fn refs_with_matching_slugs_and_the_same_ref_on_both_sides_stay_separate() {
    let first = "6889ce50d~2";
    let second = "6889ce50d^2";
    assert_ne!(checkout_key("base", first), checkout_key("base", second));
    assert_ne!(checkout_key("base", first), checkout_key("head", first));
    assert_eq!(checkout_key("head", first), checkout_key("head", first));
}

#[test]
fn alias_overlay_never_deletes_its_own_files() {
    let root = std::env::temp_dir().join(format!("stilra-micro-worktree-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for folder in [HARNESS, "libs/platform/sys/src", "crate/benches"] {
        fs::create_dir_all(root.join(folder)).unwrap();
    }
    fs::write(root.join(SYS_LIB), "pub mod bench_host;").unwrap();
    fs::write(root.join("crate/benches/a.rs"), "fn main() {}").unwrap();
    let tree = Tree {
        root: root.clone(),
        target: None,
        revision: "test".into(),
    };
    let alias = root.join("alias");
    std::os::unix::fs::symlink(&root, &alias).unwrap();
    let other = Tree {
        root: alias,
        target: None,
        revision: "test".into(),
    };
    assert!(tree.overlay(&other, Path::new("crate")).is_err());
    assert!(root.join("crate/benches/a.rs").exists());
    fs::remove_dir_all(root).unwrap();
}
