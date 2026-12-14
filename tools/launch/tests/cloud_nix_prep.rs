//! Completion manifests and command counts with an isolated Nix command fixture.

#[test]
fn preparation_requires_verified_outputs_and_serializes_completion() {
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cloud_nix_prep/cases.py");
    let output = std::process::Command::new("python3")
        .arg(script)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("run cloud Nix preparation fixtures");

    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
