//! The GlobalShortcuts portal backend: the first-approval dialog records a key or an
//! extra mouse button, wm fires `Activated` for the recorded trigger, and the manage
//! editor removes it again (`ShortcutsChanged`).

use stilra_journey::portalshare::{self, Desk, Kind, Message, Type, Value, options, response};
use stilra_journey::{Clock, Control, Input, Journey, Meta, Options, Rect, frame};

const KEY: Meta = Meta {
    name: "portal_shortcut_key",
    risk: "a key recorded in the GlobalShortcuts dialog is not returned to the app, does not \
           fire Activated when pressed, or survives Remove in the manage editor",
    doc: "docs/behavior/behavior-capture.md#screen-sharing",
    paths: &[
        "packages/wm/wm-portal/src/shortcuts",
        "packages/wm/wm-portal/src/picker/bind_ui",
        "packages/wm/wm/src/handlers/capture",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/portal_cases.py bind_shortcut (case portal, steps 'bind and \
               trigger a global shortcut', 'remove the trigger and keep the empty Remove \
               button inert')",
};

const BUTTON: Meta = Meta {
    name: "portal_shortcut_button",
    risk: "the GlobalShortcuts dialog accepts a bare left button (taking over the pointer), \
           or an extra mouse button recorded as a trigger does not fire Activated and \
           Deactivated",
    doc: "docs/behavior/behavior-capture.md#screen-sharing",
    paths: &[
        "packages/wm/wm-portal/src/shortcuts",
        "packages/wm/wm-portal/src/picker/bind_ui",
        "packages/wm/wm/src/handlers/capture",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/portal_buttons.py bind_button_shortcut (case portal, step \
               'bind a global shortcut to the extra mouse button')",
};
stilra_journey::catalog!(KEY, BUTTON);

const SHORTCUTS: &str = "org.freedesktop.impl.portal.GlobalShortcuts";
const MANAGE: &str = "org.stilra.PortalShortcuts";
const APP: &str = "org.stilra.JourneyCapture";
const SESSION: &str = "/org/freedesktop/portal/desktop/session/1_1/keys";
const SIZE: (i32, i32) = (1670, 939);
/// Bind dialog points (portal_cases.py, portal_buttons.py; logical = output pixels here).
/// One shortcut hides search: trigger 867-1027 x 437-469, Allow 903-1027 x 525-557.
const RECORD: (i32, i32) = (947, 453);
const ALLOW: (i32, i32) = (965, 541);
/// Search shown (Ctrl+F): the card grows and rows and actions move down by this.
const SEARCH: i32 = 20;
/// Manage: trigger 827-939, Remove 947-1027 at y 441-473; Save 903-1027 at y 497-529.
const REMOVE: (i32, i32) = (987, 457);
const SAVE: (i32, i32) = (965, 513);
const BTN_EXTRA: u32 = 276;
/// The first row's label and trigger button, search hidden.
const ROW_LABEL: Rect = [643, 444, 80, 18];
const TRIGGER_RECT: Rect = [893, 438, 108, 30];
/// The manage editor's row label and trigger button.
const MANAGE_LABEL: Rect = [643, 448, 80, 18];
const MANAGE_TRIGGER: Rect = [833, 442, 100, 30];
/// The row label and trigger button with search shown (`SEARCH` lower).
const SEARCH_LABEL: Rect = [643, 464, 80, 18];
const SEARCH_TRIGGER: Rect = [893, 458, 108, 30];

fn s(text: &str) -> Value {
    Value::String(text.into())
}

fn request(token: &str) -> Value {
    Value::Path(format!(
        "/org/freedesktop/portal/desktop/request/1_1/{token}"
    ))
}

fn sv_type() -> Type {
    Type::Array(Box::new(Type::Entry(
        Box::new(Type::Basic('s')),
        Box::new(Type::Basic('v')),
    )))
}

/// `a(sa{sv})` with one shortcut.
fn shortcut(id: &str, description: &str, preferred: &str) -> Value {
    let mut properties = vec![("description", s(description))];

    if !preferred.is_empty() {
        properties.push(("preferred_trigger", s(preferred)));
    }

    Value::Array(
        Type::Struct(vec![Type::Basic('s'), sv_type()]),
        vec![Value::Struct(vec![s(id), options(properties)])],
    )
}

fn boot(journey: &mut Journey) -> Desk {
    let mut desk = Desk::start(journey);
    desk.wm_portal(journey, env!("CARGO_BIN_EXE_wm-portal"), &[]);
    desk.add_match(journey, &format!("type='signal',interface='{SHORTCUTS}'"));
    let create = Desk::impl_call(
        SHORTCUTS,
        "CreateSession",
        vec![
            request("create"),
            Value::Path(SESSION.into()),
            s(APP),
            options(vec![]),
        ],
    );
    let serial = desk.send(create);
    let reply = desk.reply(journey, serial);
    assert_eq!(response(&reply).0, 0, "CreateSession: {reply:?}");

    desk
}

/// Sends BindShortcuts and waits for its dialog; returns the call serial.
fn bind(journey: &mut Journey, desk: &mut Desk, token: &str, shortcuts: Value) -> u32 {
    let call = Desk::impl_call(
        SHORTCUTS,
        "BindShortcuts",
        vec![
            request(token),
            Value::Path(SESSION.into()),
            shortcuts,
            s(""),
            options(vec![]),
        ],
    );
    let serial = desk.send(call);
    desk.until(journey, "the shortcut dialog", |journey, _| {
        journey.layer("wm-share").is_some()
    });

    serial
}

/// `(id, trigger_description)` of each shortcut in a bind answer.
fn bound(reply: &Message) -> Vec<(String, String)> {
    let (code, results) = response(reply);
    assert_eq!(code, 0, "bind answer {reply:?}");
    let Some(Value::Array(_, entries)) = results.get("shortcuts") else {
        panic!("no shortcuts in {results:?}");
    };

    entries.iter().map(entry).collect()
}

fn entry(value: &Value) -> (String, String) {
    let Value::Struct(fields) = value else {
        panic!("shortcut {value:?}")
    };

    let [Value::String(id), properties] = fields.as_slice() else {
        panic!("{fields:?}")
    };

    let trigger = match properties
        .as_dict_sv()
        .ok()
        .and_then(|m| m.get("trigger_description").cloned())
    {
        Some(Value::String(text)) => text.clone(),
        _ => String::new(),
    };

    (id.clone(), trigger)
}

fn signal(journey: &mut Journey, desk: &mut Desk, member: &'static str) -> Message {
    desk.until_message(journey, &format!("the {member} signal"), |m| {
        m.kind == Kind::Signal && m.member.as_deref() == Some(member)
    })
}

fn button(journey: &mut Journey, code: u32) {
    for down in [true, false] {
        journey.input(Input::Button { code, down });
        journey.advance(std::time::Duration::ZERO);
    }
}

#[test]
fn portal_shortcut_key() {
    let options_size = Options {
        size: SIZE,
        ..Options::default()
    };

    stilra_journey::run(&KEY, options_size, |journey: &mut Journey| {
        let mut desk = boot(journey);
        let blank = journey.frame();
        let serial = bind(
            journey,
            &mut desk,
            "bind",
            shortcut("capture-test", "Capture test", ""),
        );
        let opened = desk.until_frame(journey, "the shortcut row to paint", |frame| {
            frame::max_difference(&blank, frame, ROW_LABEL) > 40
        });

        // One shortcut hides search; Ctrl+F reveals it and the card grows to fit.
        let row = SEARCH_LABEL;
        desk.until_changed(journey, "Ctrl+F to show the search", ROW_LABEL, 40, |j| {
            j.key("Ctrl+f");
        });
        let shown = desk.until_frame(journey, "the row below the search", |frame| {
            frame::max_difference(&opened, frame, row) > 40
        });

        // The search field filters rows: a miss hides the row, a match shows it again.
        desk.until_changed(journey, "a missed search to hide the row", row, 40, |j| {
            j.text("broken");
        });
        journey.key("Shift+Home");
        journey.text("capture");
        desk.until_frame(journey, "a matching search to show the row", |frame| {
            frame::max_difference(&shown, frame, row) <= 8
        });

        desk.until_changed(journey, "the key to be recorded", SEARCH_TRIGGER, 40, |j| {
            portalshare::click(j, RECORD.0, RECORD.1 + SEARCH);
            j.key("Ctrl+Shift+j");
        });
        portalshare::click(journey, ALLOW.0, ALLOW.1 + SEARCH);
        let answer = bound(&desk.reply(journey, serial));
        assert_eq!(answer.len(), 1, "{answer:?}");
        assert_eq!(answer[0].0, "capture-test");
        assert!(
            !answer[0].1.is_empty(),
            "recorded key has no trigger description"
        );

        journey.key("Ctrl+Shift+j");
        let activated = signal(journey, &mut desk, "Activated");
        assert_eq!(
            activated.body[..2],
            [Value::Path(SESSION.into()), s("capture-test")],
            "Activated for the wrong shortcut"
        );

        // The manage editor: Remove clears the trigger, Allow saves it.
        let manage = Message::call(
            portalshare::WM_PORTAL,
            portalshare::OBJECT,
            MANAGE,
            "Manage",
            vec![s(APP)],
        );
        let serial = desk.send(manage);
        let reply = desk.reply(journey, serial);
        assert_eq!(reply.kind, Kind::Return, "Manage: {reply:?}");
        desk.until(journey, "the manage editor", |journey, _| {
            journey.layer("wm-share").is_some()
        });
        desk.until_frame(journey, "the editor row to paint", |frame| {
            frame::max_difference(&blank, frame, MANAGE_LABEL) > 40
        });
        desk.until_changed(
            journey,
            "Remove to clear the trigger",
            MANAGE_TRIGGER,
            40,
            |j| {
                portalshare::click(j, REMOVE.0, REMOVE.1);
            },
        );
        portalshare::click(journey, SAVE.0, SAVE.1);
        let changed = signal(journey, &mut desk, "ShortcutsChanged");
        let Some(Value::Array(_, entries)) = changed.body.get(1) else {
            panic!("ShortcutsChanged body {changed:?}");
        };

        let entries: Vec<_> = entries.iter().map(entry).collect();
        assert_eq!(
            entries,
            [("capture-test".to_owned(), String::new())],
            "trigger survived Remove"
        );
    });
}

#[test]
fn portal_shortcut_button() {
    let options_size = Options {
        size: SIZE,
        ..Options::default()
    };

    stilra_journey::run(&BUTTON, options_size, |journey: &mut Journey| {
        let mut desk = boot(journey);

        // A bare left button would take over the pointer: refused, left out of the answer.
        let serial = bind(
            journey,
            &mut desk,
            "left",
            shortcut("bare-left", "Push to talk", "BTN_LEFT"),
        );
        portalshare::click(journey, ALLOW.0, ALLOW.1);
        assert_eq!(
            bound(&desk.reply(journey, serial)),
            [],
            "bare left button accepted"
        );
        desk.until(journey, "the dialog to close", |journey, _| {
            journey.layer("wm-share").is_none()
        });

        let blank = journey.frame();
        let serial = bind(
            journey,
            &mut desk,
            "extra",
            shortcut("push-to-talk", "Push to talk", ""),
        );
        desk.until_frame(journey, "the shortcut row to paint", |frame| {
            frame::max_difference(&blank, frame, ROW_LABEL) > 40
        });
        desk.until_changed(
            journey,
            "the extra button to be recorded",
            TRIGGER_RECT,
            40,
            |j| {
                portalshare::click(j, RECORD.0, RECORD.1);
                button(j, BTN_EXTRA);
            },
        );
        portalshare::click(journey, ALLOW.0, ALLOW.1);
        let answer = bound(&desk.reply(journey, serial));
        assert_eq!(
            answer,
            [("push-to-talk".to_owned(), "Extra Button".to_owned())],
            "extra button not recorded"
        );

        button(journey, BTN_EXTRA);

        for member in ["Activated", "Deactivated"] {
            let message = signal(journey, &mut desk, member);
            assert_eq!(
                message.body[..2],
                [Value::Path(SESSION.into()), s("push-to-talk")],
                "{member} for the wrong shortcut"
            );
        }
    });
}
