//! Screenshot PickColor: the picker covers an output, wm captures it as one
//! still, the click reads a pixel and answers `color` as `(ddd)`.
use crate::support::{OBJECT_PATH, PORTAL_NAME, SCREENSHOT, options, path, response, string};

use super::{
    screenshot::{APP, ORANGE, OUTPUT, portal, produce},
    streams::FULL,
};

use stilra_dbus::{Message, Value};

const REQUEST: &str = "/org/freedesktop/portal/desktop/request/1_1/color";

/// `wm_share_session_v1.reason` client.
const REASON_CLIENT: u32 = 0;

fn pick_color_call() -> Message {
    Message::call(
        PORTAL_NAME,
        OBJECT_PATH,
        SCREENSHOT,
        "PickColor",
        vec![path(REQUEST), string(APP), string(""), options(vec![])],
    )
}

#[test]
fn pick_color_answers_the_clicked_pixel_as_unit_doubles() {
    let (mut flow, frontend) = portal("color 5 7");
    let serial = flow.send(frontend, pick_color_call());

    produce(&mut flow, FULL);

    let reply = response(&flow.reply_to(frontend, serial));
    let Some(Value::Struct(color)) = reply.results.get("color") else {
        panic!("no color in {:?}", reply.results);
    };

    assert_eq!(reply.code, 0);

    // ORANGE is 0xff8000.
    let expected = [1.0, f64::from(0x80_u8) / 255.0, 0.0];

    assert_eq!(color.len(), 3);

    for (channel, want) in color.iter().zip(expected) {
        let Value::Double(got) = channel else {
            panic!("channel is not a double: {channel:?}");
        };

        assert!((got - want).abs() < 1e-9, "{color:?}");
    }

    assert_eq!(ORANGE, 0x00ff_8000);
    assert_eq!(
        flow.wm().session(0).source,
        crate::support::wm_capture::SourceSpec::Still(Box::new(
            crate::support::wm_capture::SourceSpec::Output {
                name: OUTPUT.into()
            }
        ))
    );

    // wm's session ends once the frame is read.
    flow.until(|flow| flow.wm.as_ref().unwrap().session(0).stopped == Some(REASON_CLIENT));
}

#[test]
fn cancelled_color_pick_answers_response_1_and_captures_nothing() {
    let (mut flow, frontend) = portal("cancel");
    let reply = flow.call(frontend, pick_color_call());

    assert_eq!(response(&reply).code, 1);
    assert!(flow.wm().sessions().is_empty());
}

#[test]
fn closing_the_request_cancels_a_pending_color_pick() {
    let (mut flow, frontend) = portal("hold");
    let serial = flow.send(frontend, pick_color_call());
    let close = Message::call(
        PORTAL_NAME,
        REQUEST,
        "org.freedesktop.impl.portal.Request",
        "Close",
        vec![],
    );

    flow.call(frontend, close);

    assert_eq!(response(&flow.reply_to(frontend, serial)).code, 1);
}
