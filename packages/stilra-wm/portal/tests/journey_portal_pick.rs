//! PickColor through the Stilra portal backend: the overlay loupe follows the
//! pointer, a click answers the output pixel, and a pick whose frontend leaves
//! gives the screen back. The test owns the frontend name, as in journey_portal.rs.

use stilra_journey::portalshare::{self, Desk, Message, Value, options, response};
use stilra_journey::{Journey, Meta, Options};

const PICK: Meta = Meta {
    name: "portal_pick_color",
    risk: "PickColor answers a colour other than the output pixel under the click, or the \
           pick overlay ignores the pointer or stays on screen after the pick",
    doc: "docs/usage/capture.md#screen-sharing",
    paths: &[
        "packages/stilra-wm/portal/src/screenshot",
        "packages/stilra-wm/portal-picker/src",
        "packages/stilra-wm/portal-picker/ui/src",
        "packages/stilra-wm/main/tests/unit/handlers/capture",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/capture-proto/src",
    ],
    replaces: "python journey portal_cases.py portal_requests (case portal, step 'pick a \
               color from the wallpaper')",
    ..Meta::DEFAULT
};
stilra_journey::catalog!(PICK);

const SCREENSHOT_IMPL: &str = "org.freedesktop.impl.portal.Screenshot";
/// The output, sized like the Python suite's logical desktop (1920x1080 at 1.15).
const SIZE: (i32, i32) = (1670, 939);

fn pick_call(token: &str) -> Message {
    Desk::impl_call(
        SCREENSHOT_IMPL,
        "PickColor",
        vec![
            Value::Path(format!(
                "/org/freedesktop/portal/desktop/request/1_1/{token}"
            )),
            Value::String("org.stilra.JourneyCapture".into()),
            Value::String(String::new()),
            options(vec![]),
        ],
    )
}

#[test]
fn portal_pick_color() {
    let options = Options {
        size: SIZE,
        ..Options::default()
    };

    stilra_journey::run(&PICK, options, |journey: &mut Journey| {
        let client = journey.add_client();
        journey.client(client).create_window("pick", 0x2a_8c_5e);
        journey.until_mapped("pick");
        let [x, y, width, height] = journey.content("pick");
        let point = (x + width / 3, y + height / 3);
        let before = journey.frame();
        let expected = before.rgb(point.0 as usize, point.1 as usize);
        let mut desk = Desk::start(journey);
        desk.wm_portal(journey, env!("CARGO_BIN_EXE_stilra-portal"), &[]);

        let serial = desk.send(pick_call("pick"));
        desk.until(journey, "the pick overlay", |journey, _| {
            journey.layer("wm-share").is_some()
        });
        // The loupe follows the pointer: the overlay repaints around the new position.
        let around = [point.0 - 60, point.1 - 60, 120, 120];
        desk.until_changed(journey, "the loupe to follow the pointer", around, 8, |j| {
            portalshare::point(j, point.0, point.1);
        });
        portalshare::click(journey, point.0, point.1);
        let reply = desk.reply(journey, serial);
        let (code, results) = response(&reply);
        assert_eq!(code, 0, "PickColor failed: {reply:?}");
        let Some(Value::Struct(channels)) = results.get("color") else {
            panic!("no color in {results:?}");
        };

        let picked: Vec<f64> = channels
            .iter()
            .map(|c| match c {
                Value::Double(value) => *value * 255.0,
                other => panic!("channel {other:?}"),
            })
            .collect();
        assert!(
            picked
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - f64::from(b)).abs() < 1.0),
            "picked {picked:?}, output pixel {expected:?}"
        );
        desk.until(journey, "the pick overlay to close", |journey, _| {
            journey.layer("wm-share").is_none()
        });

        // A pending pick ends with its frontend: the overlay must not keep the screen.
        desk.send(pick_call("pick2"));
        desk.until(journey, "the second pick overlay", |journey, _| {
            journey.layer("wm-share").is_some()
        });
        let release = Message::bus(
            "ReleaseName",
            vec![Value::String(portalshare::FRONTEND.into())],
        );
        desk.send(release);
        desk.until(
            journey,
            "the overlay to close with its frontend",
            |journey, _| journey.layer("wm-share").is_none(),
        );
        let after = desk.until_frame(journey, "the window to show again", |frame| {
            frame.rgb(point.0 as usize, point.1 as usize) == expected
        });
        assert_eq!(after.rgb(point.0 as usize, point.1 as usize), expected);
    });
}
