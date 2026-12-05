//! Pending Start while the picker holds: Request.Close, Session.Close and
//! frontend replacement.
use crate::support::{
    FRONTEND_NAME, Flow, response,
    screencast::{Session, send_request_close},
    string,
};

use stilra_dbus::{Kind, Message};

const APP: &str = "org.example.App";
const HOLD: (&str, &str) = ("WM_TEST_PORTAL_PICK", "hold");
const SESSION_SIGNALS: &str = "type='signal',interface='org.freedesktop.impl.portal.Session'";

/// Creates and selects; Start is sent and left pending in the held picker.
fn pending_start(flow: &mut Flow, session: &mut Session) -> (String, u32) {
    assert_eq!(session.create(flow).code, 0);
    assert_eq!(session.select(flow, 2, None), 0);

    session.send_start(flow)
}

#[test]
fn closing_request_or_session_ends_pending_start() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.start_portal(frontend, &[HOLD]);

    let mut first = Session::new(frontend, "s1", APP);
    let (request, start) = pending_start(&mut flow, &mut first);
    let close = send_request_close(&mut flow, frontend, &request);

    assert_eq!(flow.reply_to(frontend, close).kind, Kind::Return);
    assert_eq!(response(&flow.reply_to(frontend, start)).code, 1);

    let mut second = Session::new(frontend, "s2", APP);
    let (_, start) = pending_start(&mut flow, &mut second);
    let close = second.send_close(&mut flow);

    assert_eq!(response(&flow.reply_to(frontend, start)).code, 2);
    assert_eq!(flow.reply_to(frontend, close).kind, Kind::Return);
}

#[test]
fn frontend_disconnect_closes_sessions_silently() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.start_portal(frontend, &[HOLD]);

    let mut old = Session::new(frontend, "s1", APP);

    pending_start(&mut flow, &mut old);

    let successor = flow.peer();
    let add_match = Message::bus("AddMatch", vec![string(SESSION_SIGNALS)]);

    assert_eq!(flow.call(successor, add_match).kind, Kind::Return);
    flow.watch_owner(successor, FRONTEND_NAME);
    flow.disconnect(frontend);
    assert_eq!(flow.owner_change(successor, FRONTEND_NAME), "");
    flow.own(successor, FRONTEND_NAME);

    // The old session path is free again: its session was dropped.
    let mut renewed = Session::new(successor, "s1", APP);

    assert_eq!(renewed.create(&mut flow).code, 0);
    assert!(!flow.has_received(successor, |message| {
        message.member.as_deref() == Some("Closed")
    }));
}
