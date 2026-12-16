use super::fixture::{APP, Fixture};

#[test]
fn approved_revocation_drains_both_statuses_and_sends_one_clear() {
    for remember in [false, true] {
        let mut h = Fixture::new();
        let session = h.session("one", APP);
        let call = h.bind(&session, &[("talk", "CTRL+j")], false);
        h.status(&session, "talk", true);
        h.allow(h.ticket(), &[("talk", "CTRL+j")], remember);
        h.revoke(APP, "talk");
        h.revoke(APP, "talk");
        assert_eq!(h.wm.clears(&session, "talk"), 1);
        assert_eq!(h.pending(), 1);
        assert_eq!(h.saved(APP, "talk"), None);

        h.status(&session, "talk", true);
        assert_eq!(h.pending(), 1);
        assert_eq!(h.trigger(&session, "talk"), None);
        let blocked = h.bind(&session, &[("other", "CTRL+k")], false);
        assert_eq!(h.response(blocked), 2);
        h.status(&session, "talk", false);
        assert_eq!(h.pending(), 0);
        assert_eq!(h.response(call), 0);
        assert_eq!(h.trigger(&session, "talk"), Some(""));
        assert_eq!(h.saved(APP, "talk"), None);
    }
}

#[test]
fn a_resolved_target_waits_for_one_clear_without_changing_other_items() {
    let mut h = Fixture::new();
    let session = h.session("one", APP);
    let requested = [("talk", "CTRL+j"), ("other", "CTRL+k")];
    let call = h.bind(&session, &requested, false);
    h.status(&session, "talk", true);
    h.status(&session, "other", true);
    h.allow(h.ticket(), &requested, true);
    h.status(&session, "talk", true);

    h.revoke(APP, "talk");
    assert_eq!(h.wm.clears(&session, "talk"), 1);
    assert_eq!(h.wm.clears(&session, "other"), 0);
    h.status(&session, "other", true);
    assert_eq!(h.pending(), 1);
    h.status(&session, "talk", false);
    assert_eq!(h.response(call), 0);
    assert_eq!(h.trigger(&session, "talk"), Some(""));
    assert_eq!(h.trigger(&session, "other"), Some("CTRL+k"));
    assert_eq!(h.saved(APP, "talk"), None);
    assert_eq!(h.saved(APP, "other"), Some("CTRL+k"));
}

#[test]
fn cached_approval_cannot_finish_after_revocation() {
    let mut h = Fixture::new();
    h.remember(APP, "talk", "CTRL+j");
    let session = h.session("one", APP);
    let call = h.bind(&session, &[("talk", "CTRL+j")], false);
    assert!(h.dialogs.open.is_empty());
    h.revoke(APP, "talk");
    assert_eq!(h.wm.clears(&session, "talk"), 1);
    h.status(&session, "talk", true);
    assert_eq!(h.pending(), 1);
    h.status(&session, "talk", false);
    assert_eq!(h.response(call), 0);
    assert_eq!(h.trigger(&session, "talk"), Some(""));
    assert_eq!(h.saved(APP, "talk"), None);
}

#[test]
fn a_fresh_other_session_grant_survives_old_retirement() {
    // v4 has already judged an unchanged trigger when its dialog is answered.
    // This places a fresh Store write before the old final ack without reordering WM events.
    let mut h = Fixture::version(4);
    let old = h.session("old", APP);
    let fresh = h.session("fresh", APP);
    let old_call = h.bind(&old, &[("talk", "CTRL+j")], false);
    h.status(&old, "talk", true);
    let old_ticket = h.ticket();
    let fresh_call = h.bind(&fresh, &[("talk", "CTRL+k")], false);
    h.status(&fresh, "talk", true);
    let fresh_ticket = h.ticket();
    h.allow(old_ticket, &[("talk", "CTRL+l")], true);
    h.revoke(APP, "talk");
    assert_eq!(h.wm.clears(&old, "talk"), 1);
    assert_eq!(h.wm.clears(&fresh, "talk"), 0);

    h.allow(fresh_ticket, &[("talk", "CTRL+k")], true);
    assert_eq!(h.response(fresh_call), 0);
    assert_eq!(h.saved(APP, "talk"), Some("CTRL+k"));
    h.status(&old, "talk", true);
    h.status(&old, "talk", false);
    assert_eq!(h.response(old_call), 0);
    assert_eq!(h.saved(APP, "talk"), Some("CTRL+k"));
    assert_eq!(h.trigger(&fresh, "talk"), Some("CTRL+k"));
    assert_eq!(h.trigger(&old, "talk"), Some(""));
}

#[test]
fn a_later_first_bind_can_receive_fresh_approval() {
    let mut h = Fixture::new();
    let old = h.session("old", APP);
    let call = h.bind(&old, &[("talk", "CTRL+j")], false);
    h.status(&old, "talk", true);
    h.allow(h.ticket(), &[("talk", "CTRL+j")], true);
    h.revoke(APP, "talk");
    assert_eq!(h.wm.clears(&old, "talk"), 1);
    h.status(&old, "talk", true);
    h.status(&old, "talk", false);
    assert_eq!(h.response(call), 0);

    let fresh = h.session("fresh", APP);
    let call = h.bind(&fresh, &[("talk", "CTRL+k")], false);
    h.status(&fresh, "talk", true);
    h.allow(h.ticket(), &[("talk", "CTRL+k")], true);
    h.status(&fresh, "talk", true);
    assert_eq!(h.response(call), 0);
    assert_eq!(h.saved(APP, "talk"), Some("CTRL+k"));
}
