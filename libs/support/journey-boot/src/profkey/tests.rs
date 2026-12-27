use super::*;

#[test]
fn rejects_partial_archives_and_failed_extracts() {
    let index = r#"[{"file":"x.seg","first_ns":0,"last_ns":1,"samples":1,"bytes":2}]"#;
    let status = r#"{"enabled":true,"segments":1}"#;
    assert!(validate_index(index, status, "root/session-segments/x.seg\n").is_ok());
    assert!(validate_index(index, status, "root/session-segments/y.seg\n").is_err());
    assert!(
        validate_index(
            index,
            r#"{"enabled":true,"segments":2}"#,
            "root/session-segments/x.seg\n"
        )
        .is_err()
    );
    assert!(
        output(
            Command::new("sh")
                .args(["-c", "echo partial; exit 1"])
                .output()
                .unwrap()
        )
        .is_err()
    );
}
