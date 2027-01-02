//! The Stilra portal backend behind the frontend: Settings appearance and fonts,
//! the access dialog and screenshots, the idle inhibitor. The test owns the frontend name, so
//! `wm-portal` takes its `org.freedesktop.impl.portal.*` calls from the test as it
//! would from `xdg-desktop-portal` (whose permission store is not Stilra's).

use stilra_journey::portalshare::{self, Desk, Message, Value, options, response};
use stilra_journey::{Journey, Meta, Options};

#[path = "journey_portal/settings.rs"]
mod settings;

const SETTINGS: Meta = Meta {
    name: "portal_settings",
    risk: "the Settings portal reports a wrong appearance or omits font settings, so GTK \
           disables text antialiasing; or the idle inhibitor request cannot be closed",
    doc: "docs/usage/display.md#appearance",
    paths: &[
        "packages/stilra-wm/portal/src/dbus",
        "packages/stilra-wm/portal-core/src",
        "libs/services/config/src/theme.rs",
    ],
    replaces: "python journey portal_cases.py portal_requests (case portal, steps 'read dark \
               appearance through the Settings portal', 'hold and release the portal idle \
               inhibitor')",
    ..Meta::DEFAULT
};

const ACCESS: Meta = Meta {
    name: "portal_screenshot_access",
    risk: "the screenshot consent dialog grants on Deny (or denies on Allow), or the \
           granted screenshot is not a private PNG of the whole output",
    doc: "docs/usage/capture.md#screenshots",
    paths: &[
        "packages/stilra-wm/portal/src/dbus",
        "packages/stilra-wm/portal-core/src",
        "packages/stilra-wm/portal-picker/src",
        "packages/stilra-wm/portal-picker/ui/src",
        "packages/stilra-wm/portal/src/screenshot",
        "packages/stilra-wm/main/tests/unit/handlers/capture",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/capture-proto/src",
    ],
    replaces: "python journey portal_cases.py portal_requests (case portal, steps 'deny a \
               Firefox-style screenshot, then grant it for a different app', 'repeat the \
               screenshot using the remembered app grant')",
    ..Meta::DEFAULT
};
const SCREENSHOT_MONITOR: Meta = Meta {
    name: "portal_screenshot_monitor",
    risk: "an app's screenshot shows another monitor than the one in use",
    ..ACCESS
};
stilra_journey::catalog!(SETTINGS, ACCESS, SCREENSHOT_MONITOR);

const ACCESS_IMPL: &str = "org.freedesktop.impl.portal.Access";
const SCREENSHOT_IMPL: &str = "org.freedesktop.impl.portal.Screenshot";
const INHIBIT_IMPL: &str = "org.freedesktop.impl.portal.Inhibit";
const REQUEST_IMPL: &str = "org.freedesktop.impl.portal.Request";
/// The output, sized like the Python suite's logical desktop (1920x1080 at 1.15).
const SIZE: (i32, i32) = (1670, 939);

fn s(text: &str) -> Value {
    Value::String(text.into())
}

fn handle(token: &str) -> Value {
    Value::Path(format!(
        "/org/freedesktop/portal/desktop/request/1_1/{token}"
    ))
}

fn start(journey: &mut Journey) -> Desk {
    let mut desk = Desk::start(journey);
    desk.wm_portal(journey, env!("CARGO_BIN_EXE_stilra-portal"), &[]);

    desk
}

fn options_default() -> Options {
    Options {
        size: SIZE,
        ..Options::default()
    }
}

#[test]
fn portal_settings() {
    stilra_journey::run(&SETTINGS, options_default(), |journey: &mut Journey| {
        let mut desk = start(journey);
        settings::check(journey, &mut desk);

        // Inhibit returns at once; the frontend's Request.Close releases it.
        // A video player asks for suspend and idle together (4 | 8); suspend alone is refused.
        let inhibit = |flags| {
            Desk::impl_call(
                INHIBIT_IMPL,
                "Inhibit",
                vec![
                    handle("inhibit"),
                    s("org.stilra.JourneyCapture"),
                    s(""),
                    Value::U32(flags),
                    options(vec![("reason", s("Presentation"))]),
                ],
            )
        };
        let serial = desk.send(inhibit(4));
        let reply = desk.reply(journey, serial);
        assert_eq!(
            reply.kind,
            stilra_journey::portalshare::Kind::Error,
            "{reply:?}"
        );
        let serial = desk.send(inhibit(12));
        let reply = desk.reply(journey, serial);
        assert_eq!(
            reply.kind,
            stilra_journey::portalshare::Kind::Return,
            "{reply:?}"
        );
        let Value::Path(path) = handle("inhibit") else {
            unreachable!()
        };

        let close = Message::call(portalshare::WM_PORTAL, &path, REQUEST_IMPL, "Close", vec![]);
        let serial = desk.send(close);
        let reply = desk.reply(journey, serial);
        assert_eq!(
            reply.kind,
            stilra_journey::portalshare::Kind::Return,
            "close: {reply:?}"
        );
    });
}

#[test]
fn portal_screenshot_access() {
    stilra_journey::run(&ACCESS, options_default(), |journey: &mut Journey| {
        let client = journey.add_client();
        journey.client(client).create_window("shot", 0x30_80_c0);
        journey.until_mapped("shot");
        let mut desk = start(journey);

        // Deny (focused first) on the card centred on the output, then Grant beside it.
        assert_eq!(
            decide(
                journey,
                &mut desk,
                "denied",
                "org.stilra.JourneyDenied",
                DENY
            ),
            1
        );
        assert_eq!(
            decide(
                journey,
                &mut desk,
                "granted",
                "org.stilra.JourneyCapture",
                GRANT
            ),
            0
        );

        let frame = journey.frame();
        let [x, y, width, height] = journey.content("shot");
        let (px, py) = ((x + width / 2) as usize, (y + height / 2) as usize);
        let shot = Desk::impl_call(
            SCREENSHOT_IMPL,
            "Screenshot",
            vec![
                handle("shot"),
                s("org.stilra.JourneyCapture"),
                s(""),
                options(vec![("interactive", Value::Bool(false))]),
            ],
        );
        let serial = desk.send(shot);
        let reply = desk.reply(journey, serial);
        let (code, results) = response(&reply);
        assert_eq!(code, 0, "screenshot failed: {reply:?}");
        let Some(Value::String(uri)) = results.get("uri") else {
            panic!("no uri in {results:?}");
        };

        let path = stilra_os::file_uri::decode(uri).expect("a file URI");
        let bytes =
            std::fs::read(&path).unwrap_or_else(|e| panic!("read the screenshot {uri}: {e}"));
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "not a PNG");
        let mode = std::os::unix::fs::PermissionsExt::mode(
            &std::fs::metadata(&path).expect("stat").permissions(),
        );
        assert_eq!(mode & 0o777, 0o600, "screenshot readable by others");
        let image = stilra_image::decode(&bytes).expect("decode the screenshot");
        assert_eq!(
            (image.width, image.height),
            (SIZE.0 as usize, SIZE.1 as usize),
            "screenshot is not the whole output"
        );
        let argb = image.pixels[py * image.width + px];
        let shot_rgb = [(argb >> 16) as u8, (argb >> 8) as u8, argb as u8];
        assert_eq!(
            shot_rgb,
            frame.rgb(px, py),
            "screenshot pixel at {px},{py} differs from the output"
        );

        // A repeated screenshot (portal_cases.py repeat): no dialog, a new file, the first
        // one left as it was.
        let again = Desk::impl_call(
            SCREENSHOT_IMPL,
            "Screenshot",
            vec![
                handle("shot_again"),
                s("org.stilra.JourneyCapture"),
                s(""),
                options(vec![("interactive", Value::Bool(false))]),
            ],
        );
        let serial = desk.send(again);
        let reply = desk.reply(journey, serial);
        assert!(journey.layer("wm-access").is_none(), "a repeat asked again");
        let (code, results) = response(&reply);
        assert_eq!(code, 0, "repeat screenshot failed: {reply:?}");
        let Some(Value::String(second)) = results.get("uri") else {
            panic!("no uri in {results:?}");
        };

        assert_ne!(second, uri, "the repeat overwrote the first screenshot");
        let second = stilra_os::file_uri::decode(second).expect("a file URI");
        assert!(
            std::fs::read(&second).is_ok_and(|b| b.starts_with(b"\x89PNG\r\n\x1a\n")),
            "the repeat wrote no PNG"
        );
        assert_eq!(
            std::fs::read(&path).expect("first screenshot"),
            bytes,
            "the repeat changed the first screenshot"
        );
    });
}

#[test]
fn portal_screenshot_monitor() {
    let options = Options {
        outputs: 2,
        ..options_default()
    };
    stilra_journey::run(&SCREENSHOT_MONITOR, options, |journey: &mut Journey| {
        let colors = [("left", 0x30_80_c0), ("right", 0xc0_80_30)];
        for (monitor, (window, color)) in (1..).zip(colors) {
            journey.key(&format!("Super+{monitor}"));
            let client = journey.add_client();
            journey.client(client).create_window(window, color);
            journey.until_mapped(window);
        }
        journey.key("Super+1");
        let mut desk = start(journey);
        let app = "org.stilra.JourneyCapture";
        assert_eq!(decide(journey, &mut desk, "granted", app, GRANT), 0);

        for (monitor, (window, color)) in (1..).zip(colors) {
            journey.key(&format!("Super+{monitor}"));
            let call = Desk::impl_call(
                SCREENSHOT_IMPL,
                "Screenshot",
                vec![
                    handle(window),
                    s(app),
                    s(""),
                    portalshare::options(vec![("interactive", Value::Bool(false))]),
                ],
            );
            let serial = desk.send(call);
            let (code, results) = response(&desk.reply(journey, serial));
            assert_eq!(code, 0, "{results:?}");
            let Some(Value::String(uri)) = results.get("uri") else {
                panic!("no uri in {results:?}");
            };
            let path = stilra_os::file_uri::decode(uri).expect("a file URI");
            let bytes = std::fs::read(path).expect("read the screenshot");
            let image = stilra_image::decode(&bytes).expect("decode the screenshot");
            assert_eq!(image.width, SIZE.0 as usize, "one monitor");
            let middle = image.pixels[image.height / 2 * image.width + image.width / 2];
            assert_eq!(middle & 0xff_ff_ff, color, "monitor {monitor}");
        }
    });
}

/// Centred 432 px modal (portal_cases.py: Deny 807-895, Allow 903-1027). This dialog has
/// no body line, so its action row sits at y 475-507 rather than the Python 523-555.
const DENY: (i32, i32) = (851, 491);
const GRANT: (i32, i32) = (965, 491);

/// One AccessDialog answered by a click at `button`; returns the response code.
fn decide(
    journey: &mut Journey,
    desk: &mut Desk,
    token: &str,
    app: &str,
    button: (i32, i32),
) -> u32 {
    let dialog = Desk::impl_call(
        ACCESS_IMPL,
        "AccessDialog",
        vec![
            handle(token),
            s(app),
            s(""),
            s("Allow Journey to take screenshots?"),
            s(""),
            s(""),
            options(vec![]),
        ],
    );
    let serial = desk.send(dialog);
    desk.until(journey, "the access dialog", |journey, _| {
        journey.layer("wm-access").is_some()
    });
    portalshare::click(journey, button.0, button.1);
    let reply = desk.reply(journey, serial);
    desk.until(journey, "the access dialog to close", |journey, _| {
        journey.layer("wm-access").is_none()
    });

    response(&reply).0
}
