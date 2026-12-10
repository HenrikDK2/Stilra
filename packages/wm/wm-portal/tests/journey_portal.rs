//! The Stilra portal backend behind the frontend: Settings appearance, the access
//! dialog and screenshots, the idle inhibitor. The test owns the frontend name, so
//! `wm-portal` takes its `org.freedesktop.impl.portal.*` calls from the test as it
//! would from `xdg-desktop-portal` (whose permission store is not Stilra's).

use stilra_journey::portalshare::{self, Desk, Message, Value, options, response};
use stilra_journey::{Clock, Control, Journey, Meta, Options};

const SETTINGS: Meta = Meta {
    name: "portal_settings",
    risk: "the Settings portal reports a light colour scheme or a wrong accent, so GTK and \
           Qt apps render light against the dark desktop; or the idle inhibitor request \
           cannot be closed",
    doc: "docs/behavior/behavior-capture.md#screenshots",
    paths: &[
        "packages/wm/wm-portal/src/dbus",
        "libs/services/config/src/theme.rs",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey portal_cases.py portal_requests (case portal, steps 'read dark \
               appearance through the Settings portal', 'hold and release the portal idle \
               inhibitor')",
};

const ACCESS: Meta = Meta {
    name: "portal_screenshot_access",
    risk: "the screenshot consent dialog grants on Deny (or denies on Allow), or the \
           granted screenshot is not a private PNG of the whole output",
    doc: "docs/behavior/behavior-capture.md#screenshots",
    paths: &[
        "packages/wm/wm-portal/src/dbus",
        "packages/wm/wm-portal/src/picker",
        "packages/wm/wm-portal/src/screenshot",
        "packages/wm/wm/src/handlers/capture",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey portal_cases.py portal_requests (case portal, steps 'deny a \
               Firefox-style screenshot, then grant it for a different app', 'repeat the \
               screenshot using the remembered app grant')",
};
stilra_journey::catalog!(SETTINGS, ACCESS);

const SETTINGS_IMPL: &str = "org.freedesktop.impl.portal.Settings";
const ACCESS_IMPL: &str = "org.freedesktop.impl.portal.Access";
const SCREENSHOT_IMPL: &str = "org.freedesktop.impl.portal.Screenshot";
const INHIBIT_IMPL: &str = "org.freedesktop.impl.portal.Inhibit";
const REQUEST_IMPL: &str = "org.freedesktop.impl.portal.Request";
const APPEARANCE: &str = "org.freedesktop.appearance";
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
    desk.wm_portal(journey, env!("CARGO_BIN_EXE_wm-portal"), &[]);

    desk
}

fn options_default() -> Options {
    Options {
        size: SIZE,
        ..Options::default()
    }
}

fn unwrap_variant(value: &Value) -> &Value {
    match value {
        Value::Variant(inner) => unwrap_variant(inner),
        other => other,
    }
}

#[test]
fn portal_settings() {
    stilra_journey::run(&SETTINGS, options_default(), |journey: &mut Journey| {
        let mut desk = start(journey);
        let call = Desk::impl_call(
            SETTINGS_IMPL,
            "Read",
            vec![s(APPEARANCE), s("color-scheme")],
        );
        let serial = desk.send(call);
        let reply = desk.reply(journey, serial);
        assert_eq!(
            reply.body.first().map(unwrap_variant),
            Some(&Value::U32(1)),
            "Settings color-scheme is not dark: {reply:?}"
        );

        let all = Desk::impl_call(
            SETTINGS_IMPL,
            "ReadAll",
            vec![Value::Array(
                stilra_journey::portalshare::Type::Basic('s'),
                vec![s(APPEARANCE)],
            )],
        );
        let serial = desk.send(all);
        let reply = desk.reply(journey, serial);
        let text = format!("{:?}", reply.body);
        assert!(
            text.contains("color-scheme"),
            "ReadAll lacks color-scheme: {text}"
        );
        let accent = accent(&reply);
        let expected = [245.0 / 255.0, 165.0 / 255.0, 36.0 / 255.0];
        assert!(
            accent
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-6),
            "accent-color {accent:?}, expected {expected:?}"
        );

        // Inhibit returns at once; the frontend's Request.Close releases it.
        let inhibit = Desk::impl_call(
            INHIBIT_IMPL,
            "Inhibit",
            vec![
                handle("inhibit"),
                s("org.stilra.JourneyCapture"),
                s(""),
                Value::U32(8),
                options(vec![("reason", s("Presentation"))]),
            ],
        );
        let serial = desk.send(inhibit);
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

/// `accent-color` `(ddd)` from a ReadAll reply `a{sa{sv}}`.
fn accent(reply: &Message) -> Vec<f64> {
    let Some(Value::Array(_, namespaces)) = reply.body.first() else {
        panic!("ReadAll body {reply:?}");
    };

    for entry in namespaces {
        let Value::Entry(_, values) = entry else {
            continue;
        };

        let Ok(map) = values.as_dict_sv() else {
            continue;
        };

        if let Some(Value::Struct(channels)) = map.get("accent-color").map(|v| unwrap_variant(v)) {
            return channels
                .iter()
                .map(|c| match c {
                    Value::Double(value) => *value,
                    other => panic!("accent channel {other:?}"),
                })
                .collect();
        }
    }

    panic!("no accent-color in {reply:?}");
}

#[test]
fn portal_screenshot_access() {
    stilra_journey::run(&ACCESS, options_default(), |journey: &mut Journey| {
        let client = journey.add_client();
        journey.client(client).create_window("shot", 0x30_80_c0);
        journey.until("the shot window to map", |j| {
            j.window("shot").content.is_some()
        });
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
        let [x, y, width, height] = journey.window("shot").content.expect("laid out");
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
