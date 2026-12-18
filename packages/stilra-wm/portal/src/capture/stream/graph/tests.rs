use super::*;

#[test]
fn notice_names_the_release_and_the_changed_activation_layout() {
    let body = unsupported_notice(Some(10612), "node activation version", 1, 2);

    assert!(
        body.starts_with("PipeWire 1.6.12 uses an unsupported layout"),
        "{body}"
    );
    assert!(
        body.contains("node activation version is 2, Stilra supports 1"),
        "{body}"
    );
}

#[test]
fn notice_for_an_old_daemon_names_the_oldest_supported_release() {
    let body = unsupported_notice(Some(10610), abi::CORE_VERSION, 10611, 10610);

    assert!(body.starts_with("PipeWire 1.6.10 uses"), "{body}");
    assert!(
        body.contains("Stilra supports PipeWire 1.6.11 and later"),
        "{body}"
    );
}

#[test]
fn notice_without_core_info_still_explains_the_failure() {
    let body = unsupported_notice(None, "node activation version", 1, 2);

    assert!(
        body.starts_with("PipeWire (unknown release) uses"),
        "{body}"
    );
}
