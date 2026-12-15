//! Command measurement must preserve output, failures and concurrent records.

#[test]
fn command_measurements_preserve_execution_contracts() {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/run_metrics.py");
    let status = std::process::Command::new("python3")
        .arg(script)
        .status()
        .unwrap();
    assert!(
        status.success(),
        "command measurement regressions: {status}"
    );
}
