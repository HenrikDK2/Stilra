//! Extracted-owner checks supplement the private-bus flow, without replacing it.
use super::{
    Approval, Verdict,
    fixture::{APP, Owner, SESSION},
};

#[test]
fn waiting_retirement_owns_two_acks_and_one_clear() {
    let mut h = Owner::new(Approval::Given);
    h.add("talk", "CTRL+j");
    h.shortcuts.pending[0].items[0].edited = true;
    h.retire("talk");
    h.retire("talk");
    assert!(matches!(h.verdict("talk"), Verdict::Retiring(2)));
    assert_eq!(h.wm.clears(SESSION, "talk"), 1);
    let item = &h.shortcuts.pending[0].items[0];
    assert!(item.trigger.is_empty());
    assert!(item.trigger_description.is_empty());
    assert!(!item.edited);

    h.status("talk", true);
    assert!(matches!(h.verdict("talk"), Verdict::Retiring(1)));
    assert!(!h.ready());
    h.retire("talk");
    assert_eq!(h.wm.clears(SESSION, "talk"), 1);
    h.status("talk", false);
    assert!(matches!(h.verdict("talk"), Verdict::Retired));
    h.retire("talk");
    assert_eq!(h.wm.clears(SESSION, "talk"), 1);
    h.complete();
    let bound = &h.shortcuts.sessions[SESSION].bound[0];
    assert_eq!(bound.id, "talk");
    assert!(bound.trigger.is_empty());
    assert!(!bound.focused);
}

#[test]
fn resolved_retirement_waits_for_one_ack_and_preserves_other_items() {
    let mut h = Owner::new(Approval::Given);
    h.add("talk", "CTRL+j");
    h.add("other", "CTRL+k");
    h.status("talk", true);
    h.retire("talk");
    assert!(matches!(h.verdict("talk"), Verdict::Retiring(1)));
    assert_eq!(h.wm.clears(SESSION, "other"), 0);
    h.status("other", true);
    assert!(!h.ready());
    h.status("talk", false);
    h.complete();
    assert_eq!(h.shortcuts.store.trigger(APP, "talk"), None);
    assert_eq!(h.shortcuts.store.trigger(APP, "other"), Some("CTRL+k"));
}

#[test]
fn retired_completion_neither_remembers_nor_forgets_a_newer_approval() {
    for remember in [false, true] {
        let mut h = Owner::new(Approval::Given);
        h.shortcuts.pending[0].remember = remember;
        h.add("talk", "CTRL+j");
        h.retire("talk");
        h.fresh_completion("CTRL+k");
        assert_eq!(h.shortcuts.store.trigger(APP, "talk"), Some("CTRL+k"));
        h.status("talk", true);
        h.status("talk", false);
        h.complete();
        assert_eq!(h.shortcuts.store.trigger(APP, "talk"), Some("CTRL+k"));
        assert!(h.shortcuts.sessions[SESSION].bound[0].trigger.is_empty());
    }
}

#[test]
fn cached_approval_retires_but_first_approval_and_focused_scope_do_not() {
    for approval in [Approval::NotNeeded, Approval::Needed, Approval::Focused] {
        let mut h = Owner::new(approval);
        h.add("talk", "CTRL+j");
        h.retire("talk");
        if approval == Approval::NotNeeded {
            assert!(matches!(h.verdict("talk"), Verdict::Retiring(2)));
            assert_eq!(h.wm.clears(SESSION, "talk"), 1);
            h.status("talk", true);
            h.status("talk", false);
            h.complete();
            assert!(h.shortcuts.sessions[SESSION].bound[0].trigger.is_empty());
        } else {
            assert!(matches!(h.verdict("talk"), Verdict::Waiting));
            assert_eq!(h.wm.clears(SESSION, "talk"), 0);
            assert_eq!(h.shortcuts.pending[0].items[0].trigger, "CTRL+j");
            h.status("talk", true);
        }
    }
}

#[test]
fn reopening_rotates_the_ticket_and_keeps_other_approved_ids_revocable() {
    let mut h = Owner::new(Approval::Given);
    h.add("talk", "CTRL+j");
    h.add("other", "CTRL+k");
    h.status("talk", false);
    h.status("other", true);
    let old_ticket = h.show_refusal();
    h.retire("talk");
    let new_ticket = h.shortcuts.pending[0].ticket;
    assert_ne!(old_ticket, new_ticket);
    assert!(h.dialogs.open.is_empty());
    assert_eq!(h.dialogs.closed, [old_ticket]);
    assert!(!h.shortcuts.pending[0].asking);
    assert!(h.shortcuts.pending[0].approval == Approval::Reopened);
    h.retire("other");
    assert!(matches!(h.verdict("talk"), Verdict::Retiring(1)));
    assert!(matches!(h.verdict("other"), Verdict::Retiring(1)));
    assert_eq!(h.wm.clears(SESSION, "talk"), 1);
    assert_eq!(h.wm.clears(SESSION, "other"), 1);
    assert_eq!(h.shortcuts.pending[0].ticket, new_ticket);
    h.status("talk", false);
    assert!(!h.ready());
    h.status("other", false);
    assert!(h.ready());
    assert!(h.shortcuts.pending[0].approval == Approval::Reopened);
    assert_eq!(h.shortcuts.store.trigger(APP, "talk"), None);
    assert_eq!(h.shortcuts.store.trigger(APP, "other"), None);
}

#[test]
fn retirement_matches_the_session_application() {
    let mut h = Owner::new(Approval::Given);
    h.add("talk", "CTRL+j");
    let ready =
        h.shortcuts
            .retire_pending("another.app", "talk", Some(&mut h.wm.link), &mut h.dialogs);
    assert!(ready.is_empty());
    assert!(h.wm.pump().is_empty());
    assert!(matches!(h.verdict("talk"), Verdict::Waiting));
    assert_eq!(h.wm.clears(SESSION, "talk"), 0);
}
