//! Seeding avoids bootstrapping a tool when its known preconditions make it a no-op.

#[test]
fn seed_wrapper_skips_bootstrap_and_preserves_explicit_execution() {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/seed_wrapper.sh");
    let status = std::process::Command::new("bash")
        .arg(script)
        .status()
        .expect("run seed wrapper regression");

    assert!(status.success(), "seed wrapper regression: {status}");
}
