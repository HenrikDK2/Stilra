//! Developer environment cache publication and failure handling without a Nix installation.

#[test]
fn environment_preparation_preserves_inputs_and_retries() {
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dev_environment/cases.py");
    let output = std::process::Command::new("python3")
        .arg(script)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("run developer environment fixtures");

    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
