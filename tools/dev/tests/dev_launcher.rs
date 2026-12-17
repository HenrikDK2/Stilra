//! Host tool launchers preserve build isolation and validate cached executables.

#[test]
fn host_launchers_validate_current_inputs() {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dev_launcher.sh");
    let status = std::process::Command::new("bash")
        .arg(script)
        .status()
        .unwrap();
    assert!(status.success(), "host launcher cache regression: {status}");
}
