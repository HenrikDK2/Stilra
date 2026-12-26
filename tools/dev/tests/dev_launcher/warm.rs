//! An eligible explicit target validates once and never re-enters Cargo. The in-process probes of
//! the warm path (one full check under the target lock, canonical lock reselection when a target
//! alias moves, a selection change after the scan) are `tools/launcher/src/cache/tests.rs`.

use super::support::{Fixture, env_of, flag, read, rewrite};
use std::fs;

#[test]
fn an_eligible_target_is_checked_without_cargo() {
    let fx = Fixture::new();
    fx.real_toolchain();
    let target = fx.base.join("warm target");
    let settings = env_of(&[("CARGO_TARGET_DIR", &target.display().to_string())]);
    fx.call("dev").envs(&settings).run();
    assert!(flag(&fx.stamp(&target), "eligible"));
    assert!(fx.call("dev").envs(&settings).run().commands.is_empty());
}

#[test]
fn nested_api_manifests_invalidate_the_warm_launcher() {
    let fx = Fixture::new();
    let root = &fx.root;
    let workspace = root.join("Cargo.toml");
    let member = "libs/platform/os/api";
    let nested = root.join(member);
    fs::create_dir_all(nested.parent().unwrap()).unwrap();
    fs::rename(root.join("tools/unrelated"), &nested).unwrap();
    let supported = read(&workspace).replace("tools/unrelated", member);
    fs::write(&workspace, &supported).unwrap();

    fx.dev();
    assert!(fx.dev().commands.is_empty());
    let manifest = nested.join("Cargo.toml");
    rewrite(
        &manifest,
        &(read(&manifest) + "\n# changed member manifest\n"),
    );
    assert!(!fx.dev().commands.is_empty());
    assert!(fx.dev().commands.is_empty());

    let other = "libs/platform/os/other";
    fs::rename(nested, root.join(other)).unwrap();
    fs::write(&workspace, supported.replace(member, other)).unwrap();
    fx.dev();
    assert_eq!(fx.dev().count("build"), 1);
}
