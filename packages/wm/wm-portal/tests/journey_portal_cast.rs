//! ScreenCast source picker through the Stilra portal backend, without PipeWire:
//! the test stands in for xdg-desktop-portal (it owns the frontend name, as in
//! journey_portal.rs) and drives the impl ScreenCast session to the picker. Every
//! leg ends without a stream: Escape, the footer Cancel and Request.Close must each
//! answer Start with "cancelled", close the picker and leave the session ready to
//! Start again. Streams, restore tokens and consumers need PipeWire and a real
//! frontend, so they stay in the full suite.

use stilra_journey::portalshare::{self, Desk, Message, Value, options, response};
use stilra_journey::{Clock, Control, Journey, Meta, Options};

const CAST: Meta = Meta {
    name: "portal_cast_picker_cancel",
    risk: "a dismissed ScreenCast picker (Escape, footer Cancel or the app's \
           Request.Close) answers anything but cancelled, stays on screen, or leaves the \
           session unable to Start again",
    doc: "docs/behavior/behavior-capture.md#screen-sharing",
    paths: &[
        "packages/wm/wm-portal/src/screencast",
        "packages/wm/wm-portal/src/screencast.rs",
        "packages/wm/wm-portal/src/picker",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/sharing_picker.py cancel_picker and prompt's Escape \
               fallback (case webrtc-share, step 'cancel a fresh picker from its footer')",
};
stilra_journey::catalog!(CAST);

const CAST_IMPL: &str = "org.freedesktop.impl.portal.ScreenCast";
const REQUEST_IMPL: &str = "org.freedesktop.impl.portal.Request";
const APP: &str = "org.stilra.JourneyCapture";
const SESSION: &str = "/org/freedesktop/portal/desktop/session/1_1/cast";
const WINDOW: u32 = 2;
const CANCELLED: u32 = 1;
/// The output, sized like the Python suite's logical desktop (1920x1080 at 1.15).
const SIZE: (i32, i32) = (1670, 939);
/// The picker footer's Cancel button on that output (sharing_picker.py cancel_picker).
const CANCEL: (i32, i32) = (1221, 643);

fn request(token: &str) -> Value {
    Value::Path(format!(
        "/org/freedesktop/portal/desktop/request/1_1/{token}"
    ))
}

fn cast_call(member: &str, token: &str, tail: Vec<Value>) -> Message {
    let mut body = vec![request(token), Value::Path(SESSION.into())];
    body.extend(tail);

    Desk::impl_call(CAST_IMPL, member, body)
}

/// Asks for a call's response and checks its code.
fn answered(desk: &mut Desk, journey: &mut Journey, serial: u32, what: &str) -> u32 {
    let reply = desk.reply(journey, serial);
    let (code, _) = response(&reply);
    assert!(code <= 2, "{what}: not a portal response: {reply:?}");

    code
}

/// Starts the selected session and waits for the picker overlay.
fn start(desk: &mut Desk, journey: &mut Journey, token: &str) -> u32 {
    let tail = vec![
        Value::String(APP.into()),
        Value::String(String::new()),
        options(vec![]),
    ];
    let serial = desk.send(cast_call("Start", token, tail));
    desk.until(journey, "the source picker", |journey, _| {
        journey.layer("wm-share").is_some()
    });

    serial
}

fn closed(desk: &mut Desk, journey: &mut Journey, what: &str) {
    desk.until(journey, what, |journey, _| {
        journey.layer("wm-share").is_none()
    });
}

#[test]
fn portal_cast_picker_cancel() {
    let setup = Options {
        size: SIZE,
        ..Options::default()
    };

    stilra_journey::run(&CAST, setup, |journey: &mut Journey| {
        let client = journey.add_client();
        journey.client(client).create_window("shared", 0x2a_8c_5e);
        journey.until("the window to map", |j| {
            j.window("shared").content.is_some()
        });
        let mut desk = Desk::start(journey);
        desk.wm_portal(journey, env!("CARGO_BIN_EXE_wm-portal"), &[]);

        let create = cast_call(
            "CreateSession",
            "create",
            vec![Value::String(APP.into()), options(vec![])],
        );
        let serial = desk.send(create);
        assert_eq!(answered(&mut desk, journey, serial, "CreateSession"), 0);
        let types = vec![("types", Value::U32(WINDOW))];
        let select = cast_call(
            "SelectSources",
            "select",
            vec![Value::String(APP.into()), options(types)],
        );
        let serial = desk.send(select);
        assert_eq!(answered(&mut desk, journey, serial, "SelectSources"), 0);

        // Escape on a fresh picker.
        let serial = start(&mut desk, journey, "escape");
        journey.key("Escape");
        let code = answered(&mut desk, journey, serial, "Start after Escape");
        assert_eq!(code, CANCELLED, "Escape did not cancel the picker");
        closed(&mut desk, journey, "the picker to close on Escape");

        // The footer Cancel on the same session: a cancel keeps it selected.
        let serial = start(&mut desk, journey, "footer");
        let cancel = [CANCEL.0 - 40, CANCEL.1 - 14, 80, 28];
        desk.until_changed(journey, "Cancel to show hover", cancel, 4, |j| {
            portalshare::point(j, CANCEL.0, CANCEL.1);
        });
        portalshare::click(journey, CANCEL.0, CANCEL.1);
        let code = answered(&mut desk, journey, serial, "Start after Cancel");
        assert_eq!(code, CANCELLED, "the footer Cancel did not cancel");
        closed(&mut desk, journey, "the picker to close on Cancel");

        // The application closes its pending request: the picker must go with it.
        let serial = start(&mut desk, journey, "closed");
        let close = Message::call(
            portalshare::WM_PORTAL,
            "/org/freedesktop/portal/desktop/request/1_1/closed",
            REQUEST_IMPL,
            "Close",
            vec![],
        );
        let closing = desk.send(close);
        desk.reply(journey, closing);
        let code = answered(&mut desk, journey, serial, "Start after Request.Close");
        assert_eq!(code, CANCELLED, "Request.Close did not cancel the Start");
        closed(&mut desk, journey, "the picker to close with its request");
    });
}
