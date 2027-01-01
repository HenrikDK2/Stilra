#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use stilra_os_files::file_tree::Stage;

#[test]
fn listing_limits_stop_the_child_and_leave_the_runner_reusable() {
    let dir = Stage::with_prefix(&env::temp_dir(), ".listing-").unwrap();
    let output = ProcessOutput::default();
    let input = dir.path().join("input.zip");
    fs::write(&input, b"PK\x03\x04fixture").unwrap();
    let (_, _, source) = checked(&input).unwrap();
    let mut failures = Vec::new();
    for (count, width, batch) in [(130_000, 1, 100), (5_120, 4_096, 4)] {
        let marker = dir.path().join(format!("finished-{width}"));
        // Stream the same listing in small blocks so the shell needn't loop per member.
        let name = "0".repeat(width);
        let block = format!("-rw------- 1 user group 0 Jan 01 2026 {name}\n").repeat(batch);
        let script = format!(
            r#"n=0
            while [ "$n" -lt {count} ]; do
                printf '%s' '{block}'
                n=$((n + {batch}))
            done
            echo completed > "$0""#
        );
        let args = [
            "/bin/sh".into(),
            "-c".into(),
            script,
            marker.to_string_lossy().into_owned(),
        ];
        let archiver = Archiver::new(&args, Format::Other).unwrap();
        let result = archiver.list(&source, &output);
        if !result.is_err_and(|e| e.kind() == io::ErrorKind::InvalidData) || marker.exists() {
            failures.push(width);
        }
    }
    assert!(
        failures.is_empty(),
        "listing completed for widths {failures:?}"
    );
    let args = [
        "/bin/sh".into(),
        "-c".into(),
        "echo '-rw------- 1 user group 4 Jan 01 2026 file'".into(),
        "archiver".into(),
    ];
    let archiver = Archiver::new(&args, Format::Other).unwrap();
    let valid = archiver.list(&source, &output).unwrap();
    assert_eq!(valid.entries, [(PathBuf::from("file"), 4)]);
}

#[test]
fn passphrase_diagnostics_override_the_last_line_only_on_failure() {
    let output = ProcessOutput::default();
    let invoke = |script: &str| {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        run(&output, command, |_| {})
    };

    let error = invoke("echo 'Missing PaSsPhRaSe!'; echo failed; exit 1").unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    let error = invoke("echo 'Missing passphras'; echo failed; exit 1").unwrap_err();
    assert_eq!(error.to_string(), "failed");
    invoke("echo passphrase.txt").unwrap();
}
