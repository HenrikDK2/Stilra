use super::{
    fixture::{APP, Fixture},
    wm::Scope,
};
use wm_portal_picker::BindOutcome;

#[test]
fn a_preapproval_revoke_does_not_replace_a_later_user_decision() {
    let mut h = Fixture::new();
    let session = h.session("one", APP);
    let call = h.bind(&session, &[("talk", "CTRL+j")], false);
    h.status(&session, "talk", true);
    let ticket = h.ticket();
    h.revoke(APP, "talk");
    assert_eq!(h.wm.clears(&session, "talk"), 0);
    h.allow(ticket, &[("talk", "CTRL+j")], true);
    h.status(&session, "talk", true);
    assert_eq!(h.response(call), 0);
    assert_eq!(h.saved(APP, "talk"), Some("CTRL+j"));
}

#[test]
fn focused_approval_is_unchanged_by_background_revocation() {
    let mut h = Fixture::new();
    let session = h.session("one", APP);
    let call = h.bind(&session, &[("talk", "CTRL+j")], true);
    h.status(&session, "talk", true);
    h.answer(h.ticket(), BindOutcome::Deny);
    assert_eq!(h.wm.commands().last().unwrap().scope, Scope::Focused);
    h.revoke(APP, "talk");
    assert_eq!(h.wm.clears(&session, "talk"), 0);
    h.status(&session, "talk", true);
    assert_eq!(h.response(call), 0);
    h.revoke(APP, "talk");
    assert_eq!(h.wm.clears(&session, "talk"), 0);
    assert_eq!(h.trigger(&session, "talk"), Some("CTRL+j"));
    assert_eq!(h.saved(APP, "talk"), None);
}

#[test]
fn narrowing_a_batch_to_focus_forgets_an_approval_remembered_earlier() {
    let mut h = Fixture::new();
    let session = h.session("one", APP);
    h.remember(APP, "talk", "CTRL+j");

    let both = h.bind(&session, &[("talk", "CTRL+j"), ("mute", "CTRL+m")], true);
    h.status(&session, "talk", true);
    h.status(&session, "mute", true);
    h.answer(h.ticket(), BindOutcome::Deny);
    h.status(&session, "talk", true);
    h.status(&session, "mute", true);
    assert_eq!(h.response(both), 0);
    assert_eq!(h.saved(APP, "talk"), None);

    // Asking for it alone opens the dialog again instead of binding it globally.
    h.bind(&session, &[("talk", "CTRL+j")], true);
    h.status(&session, "talk", true);
    assert_eq!(h.dialogs.open.len(), 1);
}

#[test]
fn revoked_reopened_dialogs_reject_old_answers_and_require_a_fresh_view() {
    let mut h = Fixture::new();
    let session = h.session("one", APP);
    let call = h.bind(&session, &[("talk", "CTRL+j")], false);
    h.status(&session, "talk", true);
    h.allow(h.ticket(), &[("talk", "CTRL+k")], true);
    h.status(&session, "talk", false);
    let old_ticket = h.ticket();
    h.revoke(APP, "talk");
    assert_eq!(h.wm.clears(&session, "talk"), 1);
    assert!(h.dialogs.open.is_empty());
    assert!(h.dialogs.closed.contains(&old_ticket));
    let sent = h.wm.commands().len();
    h.allow(old_ticket, &[("talk", "CTRL+l")], true);
    assert_eq!(h.wm.commands().len(), sent);
    assert_eq!(h.saved(APP, "talk"), None);

    h.status(&session, "talk", false);
    let fresh_ticket = h.ticket();
    assert_ne!(fresh_ticket, old_ticket);
    h.allow(old_ticket, &[("talk", "CTRL+l")], true);
    assert!(h.dialogs.open.contains_key(&fresh_ticket));
    assert_eq!(h.wm.commands().len(), sent);
    h.allow(fresh_ticket, &[("talk", "CTRL+l")], true);
    h.status(&session, "talk", true);
    assert_eq!(h.response(call), 0);
    assert_eq!(h.saved(APP, "talk"), Some("CTRL+l"));
}

#[test]
fn a_reopened_call_keeps_each_previously_approved_id_revocable() {
    let mut h = Fixture::new();
    let session = h.session("one", APP);
    let requested = [("talk", "CTRL+j"), ("other", "CTRL+k")];
    let call = h.bind(&session, &requested, false);
    h.status(&session, "talk", true);
    h.status(&session, "other", true);
    h.allow(h.ticket(), &[("talk", "CTRL+l"), ("other", "CTRL+k")], true);
    h.status(&session, "talk", false);
    h.status(&session, "other", true);
    let old_ticket = h.ticket();

    h.revoke(APP, "talk");
    h.revoke(APP, "other");
    assert_eq!(h.wm.clears(&session, "talk"), 1);
    assert_eq!(h.wm.clears(&session, "other"), 1);
    h.status(&session, "talk", false);
    assert!(h.dialogs.open.is_empty());
    h.status(&session, "other", false);
    let fresh_ticket = h.ticket();
    assert_ne!(fresh_ticket, old_ticket);
    let sent = h.wm.commands().len();
    h.allow(old_ticket, &requested, true);
    assert_eq!(h.wm.commands().len(), sent);
    assert!(h.dialogs.open.contains_key(&fresh_ticket));

    h.allow(fresh_ticket, &requested, true);
    h.status(&session, "talk", true);
    h.status(&session, "other", true);
    assert_eq!(h.response(call), 0);
    assert_eq!(h.saved(APP, "talk"), Some("CTRL+j"));
    assert_eq!(h.saved(APP, "other"), Some("CTRL+k"));
}

#[test]
fn an_invalid_trigger_reopens_immediately_without_an_additional_clear() {
    let mut h = Fixture::new();
    let session = h.session("one", APP);
    let call = h.bind(&session, &[("talk", "CTRL+j")], false);
    h.status(&session, "talk", true);
    h.allow(h.ticket(), &[("talk", "NOT+A+TRIGGER")], true);
    let old_ticket = h.ticket();
    assert_eq!(h.wm.clears(&session, "talk"), 1);

    h.revoke(APP, "talk");
    let fresh_ticket = h.ticket();
    assert_ne!(fresh_ticket, old_ticket);
    assert!(h.dialogs.closed.contains(&old_ticket));
    assert_eq!(h.wm.clears(&session, "talk"), 1);
    let sent = h.wm.commands().len();
    h.allow(old_ticket, &[("talk", "CTRL+k")], true);
    assert_eq!(h.wm.commands().len(), sent);
    assert!(h.dialogs.open.contains_key(&fresh_ticket));

    // The existing empty-trigger verdict is not a new retirement acknowledgement.
    h.status(&session, "talk", false);
    assert!(h.dialogs.open.contains_key(&fresh_ticket));
    h.allow(fresh_ticket, &[("talk", "CTRL+l")], true);
    h.status(&session, "talk", true);
    assert_eq!(h.response(call), 0);
    assert_eq!(h.saved(APP, "talk"), Some("CTRL+l"));
}

#[test]
fn manage_rejects_unknown_apps_concurrent_dialogs_and_rapid_reopen_spam() {
    use std::time::{Duration, Instant};

    let mut h = Fixture::new();
    h.remember(APP, "talk", "CTRL+j");
    h.remember("org.example.other", "mute", "CTRL+k");
    let t0 = Instant::now();

    // Unknown app with no shortcuts must not open an exclusive overlay dialog.
    let unknown = h.with(|s, env| s.manage_dialog_at("org.example.unknown", t0, env));
    assert!(unknown.is_err());
    assert!(h.dialogs.open.is_empty());

    // First valid app opens one management dialog.
    assert!(h.with(|s, env| s.manage_dialog_at(APP, t0, env)).is_ok());
    assert_eq!(h.dialogs.open.len(), 1);
    let ticket = h.ticket();

    // Concurrent Manage for a DIFFERENT valid app must be rejected (single-instance).
    let concurrent = h.with(|s, env| s.manage_dialog_at("org.example.other", t0, env));
    assert!(concurrent.is_err());
    assert_eq!(h.dialogs.open.len(), 1);

    // Dismissing the dialog starts cooldown; immediate reopen is rate-limited.
    h.answer(ticket, BindOutcome::Deny);
    assert!(h.dialogs.open.is_empty());
    let spam = h.with(|s, env| s.manage_dialog_at(APP, Instant::now(), env));
    assert!(spam.is_err());
    assert!(h.dialogs.open.is_empty());

    // After cooldown expires, a fresh Manage dialog is allowed again.
    let after = Instant::now() + Duration::from_secs(3);
    assert!(h.with(|s, env| s.manage_dialog_at(APP, after, env)).is_ok());
    assert_eq!(h.dialogs.open.len(), 1);
}

#[test]
fn cancel_preserves_already_approved_persisted_and_bound_shortcuts() {
    let mut h = Fixture::new();
    let session = h.session("one", APP);

    // Approve and persist "talk".
    let first = h.bind(&session, &[("talk", "CTRL+j")], false);
    h.status(&session, "talk", true);
    h.allow(h.ticket(), &[("talk", "CTRL+j")], true);
    h.status(&session, "talk", true);
    assert_eq!(h.response(first), 0);
    assert_eq!(h.saved(APP, "talk"), Some("CTRL+j"));
    assert_eq!(h.trigger(&session, "talk"), Some("CTRL+j"));

    // Request a batch including already-approved "talk" plus unapproved "mute", then Cancel.
    let second = h.bind(&session, &[("talk", "CTRL+j"), ("mute", "CTRL+m")], false);
    h.status(&session, "talk", true);
    h.status(&session, "mute", true);
    h.answer(h.ticket(), BindOutcome::Deny);
    assert_eq!(h.response(second), 1);

    // Already-approved persisted and bound shortcut "talk" must remain intact.
    assert_eq!(h.saved(APP, "talk"), Some("CTRL+j"));
    assert_eq!(h.trigger(&session, "talk"), Some("CTRL+j"));
    assert_eq!(h.wm.clears(&session, "talk"), 0);
}

#[test]
fn allow_omitting_an_item_still_binds_it_in_wm() {
    let mut h = Fixture::new();
    let session = h.session("one", APP);

    let call = h.bind(&session, &[("talk", "CTRL+j"), ("mute", "CTRL+m")], false);
    h.status(&session, "talk", true);
    h.status(&session, "mute", true);

    // Dialog returns Allow with only "talk" in triggers, omitting "mute".
    h.allow(h.ticket(), &[("talk", "CTRL+j")], true);

    // Under v5 check mode, both "talk" and omitted "mute" must be sent as real
    // Global binds to wm before completion so portal and wm stay in sync.
    let binds: Vec<_> =
        h.wm.commands()
            .iter()
            .filter(|cmd| cmd.scope == Scope::Global && !cmd.trigger.is_empty())
            .map(|cmd| cmd.id.as_str())
            .collect();
    assert!(binds.contains(&"talk"));
    assert!(
        binds.contains(&"mute"),
        "omitted item must still be bound in wm, got {binds:?}"
    );

    h.status(&session, "talk", true);
    h.status(&session, "mute", true);
    assert_eq!(h.response(call), 0);
    assert_eq!(h.trigger(&session, "mute"), Some("CTRL+m"));
}
