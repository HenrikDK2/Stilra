#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::permissions::grants::{Grants, source::Options};
use crate::screencast::session::Session;

fn selection() -> Selection {
    Selection {
        source: grants::source::Source::Output {
            name: "DP-1".into(),
        },
        options: Options::default(),
    }
}

#[test]
fn a_revoked_restore_never_creates_a_replacement_grant() {
    let mut grants = Grants::in_memory();
    let mut notices = Vec::new();
    let id = store_grant(
        None,
        "app",
        selection(),
        Persist::Permanent,
        &mut grants,
        &mut notices,
    )
    .unwrap();
    assert!(grants.remove(&id).is_some());

    let restored = store_grant(
        Some(id),
        "app",
        selection(),
        Persist::Permanent,
        &mut grants,
        &mut notices,
    );

    assert!(restored.is_none());
    assert_eq!(grants.iter().count(), 0);
    assert!(notices.is_empty());
}

#[test]
fn a_live_restore_keeps_its_id_and_a_new_picker_decision_can_replace_it() {
    let mut grants = Grants::in_memory();
    let mut notices = Vec::new();
    let id = store_grant(
        None,
        "app",
        selection(),
        Persist::Permanent,
        &mut grants,
        &mut notices,
    )
    .unwrap();
    let restored = store_grant(
        Some(id.clone()),
        "app",
        selection(),
        Persist::Session,
        &mut grants,
        &mut notices,
    );
    assert_eq!(restored.as_ref(), Some(&id));
    assert_eq!(grants.find(&id, "app").unwrap().persist, Persist::Permanent);

    let chosen = store_grant(
        None,
        "app",
        selection(),
        Persist::Session,
        &mut grants,
        &mut notices,
    )
    .unwrap();
    assert_ne!(chosen, id);
    assert!(grants.find(&id, "app").is_none());
    assert!(grants.find(&chosen, "app").is_some());
    assert!(matches!(notices.as_slice(), [GrantNotice::Removed { id: removed }] if removed == &id));
}

fn pending_session(ticket: u64, grant: Option<&str>, phase: Phase) -> Session {
    let mut session = Session::new(ticket, "app".into(), ":1.1".into());
    session.phase = phase;
    session.pending = Some(PendingStart {
        call: Message::call("test.portal", "/test", "test.portal", "Start", vec![]),
        handle: format!("/request/{ticket}"),
        selection: Some(selection()),
        persist: Some(Persist::Permanent),
        grant: grant.map(str::to_owned),
    });
    session
}

#[test]
fn revocation_cancels_every_pending_restore_and_preserves_other_sessions() {
    let mut cast = ScreenCast::default();
    cast.sessions.insert(
        "/first".into(),
        pending_session(1, Some("revoked"), Phase::Starting),
    );
    cast.sessions.insert(
        "/second".into(),
        pending_session(2, Some("revoked"), Phase::Starting),
    );
    cast.sessions.insert(
        "/other".into(),
        pending_session(3, Some("kept"), Phase::Starting),
    );
    cast.sessions
        .insert("/picker".into(), pending_session(4, None, Phase::Picking));
    let mut active = Session::new(5, "app".into(), ":1.1".into());
    active.phase = Phase::Started;
    cast.sessions.insert("/active".into(), active);

    let cancelled = cast.revoke_grant("revoked");
    let mut tickets: Vec<_> = cancelled.iter().map(|(ticket, _)| *ticket).collect();
    tickets.sort_unstable();
    assert_eq!(tickets, [1, 2]);
    for path in ["/first", "/second"] {
        assert_eq!(cast.sessions[path].phase, Phase::Selected);
        assert!(cast.sessions[path].pending.is_none());
    }
    assert!(cast.revoke_grant("revoked").is_empty());
    assert_eq!(cast.sessions["/other"].phase, Phase::Starting);
    assert!(cast.sessions["/other"].pending.is_some());
    assert_eq!(cast.sessions["/picker"].phase, Phase::Picking);
    assert!(cast.sessions["/picker"].pending.is_some());
    assert_eq!(cast.sessions["/active"].phase, Phase::Started);
}
