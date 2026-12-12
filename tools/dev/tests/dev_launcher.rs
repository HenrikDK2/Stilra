//! The dev tool launcher must honor the worker's isolated build directory.

#[test]
fn launcher_uses_private_cargo_target() {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dev_launcher.sh");
    let status = std::process::Command::new("bash")
        .arg(script)
        .status()
        .unwrap();
    assert!(status.success(), "dev launcher target regression: {status}");
}
