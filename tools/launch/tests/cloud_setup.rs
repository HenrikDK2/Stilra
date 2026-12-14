//! Actual Cargo freshness after isolated execution of the cloud setup script.

#[test]
fn setup_preserves_checkout_timestamps_and_cargo_freshness() {
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cloud_setup/cases.py");
    let output = std::process::Command::new("python3")
        .arg(script)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("run cloud setup Cargo fixtures");

    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
