//! Native cache identity distinguishes worktrees but resolves aliases of the same checkout.

#[test]
fn native_cloud_cache_uses_canonical_worktree_identity() {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cloud_env.sh");
    let status = std::process::Command::new("bash")
        .arg(script)
        .status()
        .expect("run native cloud environment regression");

    assert!(status.success(), "native cloud cache regression: {status}");
}
