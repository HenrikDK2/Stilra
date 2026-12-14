use super::same_output;

#[test]
fn replacement_and_rollback_must_keep_the_active_connector_and_crtc() {
    let active = (12, 7);
    assert!(same_output(active, [active, active]).is_ok());
    for changed in [(13, 7), (12, 8)] {
        assert!(same_output(active, [changed, active]).is_err());
        assert!(same_output(active, [active, changed]).is_err());
    }
}
