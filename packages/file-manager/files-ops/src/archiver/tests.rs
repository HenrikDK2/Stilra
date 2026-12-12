use super::*;
use stilra_os::file_tree::Stage;

#[test]
fn listing_limits_stop_the_child_and_leave_the_runner_reusable() {
    let dir = Stage::with_prefix(&env::temp_dir(), ".listing-").unwrap();
    let output = ProcessOutput::default();
    let input = dir.path().join("input.zip");
    fs::write(&input, b"PK\x03\x04fixture").unwrap();
    let (_, _, source) = checked(&input).unwrap();
    let mut failures = Vec::new();
    for (count, width) in [(130_000, 1), (5_120, 4_096)] {
        let marker = dir.path().join(format!("finished-{width}"));
        let script = format!(
            r#"name=$(printf '%0{width}d' 0)
            n=0
            while [ "$n" -lt {count} ]; do
                echo "-rw------- 1 user group 0 Jan 01 2026 $name"
                n=$((n + 1))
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
