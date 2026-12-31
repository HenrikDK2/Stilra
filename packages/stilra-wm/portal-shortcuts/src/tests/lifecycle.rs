use super::fixture::{APP, Fixture};

#[test]
fn closing_a_pending_session_ignores_its_late_verdict() {
    let mut h = Fixture::new();
    let session = h.session("one", APP);
    let call = h.bind(&session, &[("talk", "CTRL+j")], false);
    h.status(&session, "talk", true);
    h.allow(h.ticket(), &[("talk", "CTRL+j")], true);
    h.close(&session);
    assert_eq!(h.response(call), 2);
    assert_eq!(h.wm.unbound(), std::slice::from_ref(&session));
    h.status(&session, "talk", true);
    assert_eq!(h.pending(), 0);
    assert!(h.shortcuts.sessions.is_empty());
    assert_eq!(h.saved(APP, "talk"), None);
}

#[test]
fn frontend_loss_closes_dialogs_and_pending_bindings() {
    let mut h = Fixture::new();
    let first = h.session("first", APP);
    let first_call = h.bind(&first, &[("talk", "CTRL+j")], false);
    h.status(&first, "talk", true);
    let ticket = h.ticket();
    let second = h.session("second", APP);
    let second_call = h.bind(&second, &[("other", "CTRL+k")], false);
    h.close_all();
    assert_eq!(h.response(first_call), 2);
    assert_eq!(h.response(second_call), 2);
    assert!(h.dialogs.closed.contains(&ticket));
    assert_eq!(h.wm.unbound().len(), 2);
    h.status(&second, "other", true);
    h.allow(ticket, &[("talk", "CTRL+l")], true);
    assert!(h.shortcuts.sessions.is_empty());
    assert_eq!(h.pending(), 0);
    assert_eq!(h.saved(APP, "talk"), None);
}
