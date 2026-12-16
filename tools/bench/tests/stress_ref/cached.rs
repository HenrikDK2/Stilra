//! A cached build checkout is kept, clean and invisible to the caller's repository.

use super::evidence::manifest;
use super::fixture::{Fixture, assert_success, git_at};
use std::path::Path;

#[test]
fn cached_worktree_is_kept_clean_and_not_registered_in_the_caller_repository() {
    let fixture = Fixture::new();
    let cache = fixture.root.join("cache");
    let before = fixture.snapshot();
    let output = fixture
        .command(&["topic/stress", "--runs", "1"])
        .env("STILRA_STRESS_CACHE", "1")
        .env("STILRA_STRESS_CACHE_DIR", &*cache)
        .output()
        .unwrap();
    assert_success(&output);
    let found = manifest(&fixture.artifact());
    assert_eq!(found.get("worktree_cached"), &super::Json::Bool(true));
    let tree = Path::new(found.get("worktree").as_str().unwrap());
    assert!(
        tree.starts_with(cache.join("stilra-stress-build")),
        "{tree:?}"
    );
    assert!(tree.join(".git").exists());
    assert_eq!(
        git_at(tree, &["rev-parse", "HEAD"]),
        fixture.remote_revision
    );
    assert_eq!(
        git_at(tree, &["status", "--porcelain", "--untracked-files=normal"]),
        ""
    );
    assert_eq!(fixture.snapshot(), before);
    assert_eq!(
        fixture
            .git(&["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count(),
        1
    );
    let reused = fixture
        .command(&["topic/stress", "--runs", "1"])
        .env("STILRA_STRESS_CACHE", "1")
        .env("STILRA_STRESS_CACHE_DIR", &*cache)
        .output()
        .unwrap();
    assert_success(&reused);
    assert!(String::from_utf8_lossy(&reused.stdout).contains("reusing cached build"));
    assert_eq!(fixture.snapshot(), before);
}
