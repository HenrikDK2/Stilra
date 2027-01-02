use wm_capture_model::share::{MAX_PORTAL_INHIBITS, set_portal_inhibit};

#[stilra_unit::test]
fn share_portal_inhibits_enforces_cap_and_allows_release() {
    let mut inhibits = std::collections::HashSet::new();
    for i in 0..MAX_PORTAL_INHIBITS {
        assert!(set_portal_inhibit(
            &mut inhibits,
            (1u32, format!("h{i}")),
            true
        ));
    }
    assert_eq!(inhibits.len(), MAX_PORTAL_INHIBITS);
    // Cap + 1 is rejected; table size stays bounded.
    assert!(!set_portal_inhibit(
        &mut inhibits,
        (1u32, "overflow".into()),
        true
    ));
    assert_eq!(inhibits.len(), MAX_PORTAL_INHIBITS);

    // Removing an entry frees a slot for a new inhibit.
    assert!(set_portal_inhibit(
        &mut inhibits,
        (1u32, "h0".into()),
        false
    ));
    assert!(set_portal_inhibit(
        &mut inhibits,
        (1u32, "overflow".into()),
        true
    ));
    assert_eq!(inhibits.len(), MAX_PORTAL_INHIBITS);
}
