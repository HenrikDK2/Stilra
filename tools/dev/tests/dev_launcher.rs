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

#[test]
fn cloud_cache_tracks_inputs_and_respects_private_builds() {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cloud_cache.sh");
    let status = std::process::Command::new("bash")
        .arg(script)
        .status()
        .unwrap();
    assert!(status.success(), "native cache regression: {status}");
}

#[test]
fn guard_rejects_unknown_packages_and_wait_for_blocks_until_done() {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dev_guard.sh");
    let status = std::process::Command::new("bash")
        .arg(script)
        .env("STILRA_DEV_BIN", env!("CARGO_BIN_EXE_stilra-dev"))
        .status()
        .unwrap();
    assert!(status.success(), "dev guard regression: {status}");
}
