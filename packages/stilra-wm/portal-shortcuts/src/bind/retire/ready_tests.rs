use super::{
    Approval, Verdict,
    fixture::{APP, Owner, SESSION, item, pending, session},
};

#[test]
fn blank_and_invalid_retirement_add_no_clear_or_late_store_update() {
    for trigger in ["", "NOT+A+TRIGGER"] {
        let mut h = Owner::new(Approval::Given);
        h.add("talk", trigger);
        h.add("other", "CTRL+j");
        assert_eq!(h.wm.clears(SESSION, "talk"), 1);
        h.retire("talk");
        assert!(h.drained.is_empty());
        assert_eq!(h.wm.clears(SESSION, "talk"), 1);
        assert!(matches!(h.verdict("talk"), Verdict::Retired));
        h.fresh_completion("CTRL+k");
        // Consume the pre-existing untracked clear before the other verdict.
        h.status("talk", false);
        assert!(!h.ready());
        h.status("other", true);
        h.complete();
        assert_eq!(h.shortcuts.store.trigger(APP, "talk"), Some("CTRL+k"));
        assert_eq!(h.shortcuts.store.trigger(APP, "other"), Some("CTRL+j"));
    }
}

#[test]
fn only_changed_ready_calls_leave_the_pending_owner() {
    let mut h = Owner::new(Approval::Given);
    h.add("talk", "NOT+A+TRIGGER");
    let old_ticket = h.show_refusal();
    for (path, app) in [
        ("/same", Some(APP)),
        ("/other", Some("other.app")),
        ("/dead", None),
    ] {
        let mut request = pending(Approval::Given);
        request.session = path.into();
        h.shortcuts.next_ticket += 1;
        request.ticket = h.shortcuts.next_ticket;
        let mut item = item("talk", "CTRL+k");
        item.bind(path, Some(&mut h.wm.link), Approval::Given);
        request.items.push(item);
        h.shortcuts.pending.push(request);
        if let Some(app) = app {
            let mut session = session();
            session.app_id = app.into();
            h.shortcuts.sessions.insert(path.into(), session);
        }
    }
    assert!(h.wm.pump().is_empty());
    h.retire("talk");
    assert_eq!(h.drained.len(), 1);
    let ready = &h.drained[0];
    assert_eq!(ready.session, SESSION);
    assert_ne!(ready.ticket, old_ticket);
    assert!(!ready.asking);
    assert!(ready.approval == Approval::Reopened);
    assert!(matches!(ready.items[0].verdict, Verdict::Retired));
    let remaining = &h.shortcuts.pending;
    assert_eq!(
        remaining
            .iter()
            .map(|request| request.session.as_str())
            .collect::<Vec<_>>(),
        ["/same", "/other", "/dead"]
    );
    assert!(matches!(
        remaining[0].items[0].verdict,
        Verdict::Retiring(2)
    ));
    assert!(matches!(remaining[1].items[0].verdict, Verdict::Waiting));
    assert!(matches!(remaining[2].items[0].verdict, Verdict::Waiting));
    assert_eq!(h.wm.clears(SESSION, "talk"), 1);
    assert_eq!(h.wm.clears("/same", "talk"), 1);
    assert_eq!(h.wm.clears("/other", "talk"), 0);
    assert_eq!(h.wm.clears("/dead", "talk"), 0);
}
