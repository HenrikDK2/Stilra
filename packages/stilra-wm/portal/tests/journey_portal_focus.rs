//! A portal-only shortcut can work locally without giving the requester global input.
use std::time::Duration;
use stilra_journey::portalshare::{self, Desk, Kind, Message, Type, Value, options, response};
use stilra_journey::{Control, Input, Journey, Meta, Options};

const FOCUS: Meta = Meta {
    name: "portal_shortcut_focus",
    risk: "denial breaks focused shortcuts, leaks other clients’ input or leaves push-to-talk held",
    doc: "docs/usage/capture.md#screen-sharing",
    paths: &[
        "packages/stilra-wm/portal-shortcuts/src",
        "packages/stilra-wm/portal-picker/ui/src/bind/ui",
        "packages/stilra-wm/main/tests/unit/handlers/capture/share",
        "packages/stilra-wm/main/src/capture/share.rs",
        "packages/stilra-wm/input-ops/src/lib.rs",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/capture-proto/src",
        "packages/stilra-wm/input-ops/src/keys.rs",
    ],
    replaces: "",
    ..Meta::DEFAULT
};
const SCOPE: Meta = Meta {
    name: "portal_shortcut_scope",
    risk: "a narrowed permission silently regains global access from a remembered trigger",
    ..FOCUS
};
stilra_journey::catalog!(FOCUS, SCOPE);

const SHORTCUTS: &str = "org.freedesktop.impl.portal.GlobalShortcuts";
const APP: &str = "discord";
const BINDING: &str = "talk";
const KEY_UP: u32 = 103;
const DENY: i32 = 875;
const GLOBAL: i32 = 989;
const BUTTON_ROW: i32 = 582;

fn text(value: &str) -> Value {
    Value::String(value.into())
}

fn request(token: &str) -> Value {
    Value::Path(format!(
        "/org/freedesktop/portal/desktop/request/1_0/{token}"
    ))
}

/// Use the real bus owner in the XDG session path. The app token carries no authority.
fn create(journey: &mut Journey, desk: &mut Desk) -> Value {
    let bus = "org.freedesktop.DBus";
    let serial = desk.send(Message::call(
        bus,
        "/org/freedesktop/DBus",
        bus,
        "GetNameOwner",
        vec![text(portalshare::FRONTEND)],
    ));
    let reply = desk.reply(journey, serial);
    let [Value::String(owner)] = reply.body.as_slice() else {
        panic!("{reply:?}")
    };
    let sender = owner.trim_start_matches(':').replace('.', "_");
    let session = Value::Path(format!(
        "/org/freedesktop/portal/desktop/session/{sender}/voice"
    ));
    let serial = desk.send(Desk::impl_call(
        SHORTCUTS,
        "CreateSession",
        vec![
            request("create"),
            session.clone(),
            text(APP),
            options(vec![]),
        ],
    ));
    assert_eq!(response(&desk.reply(journey, serial)).0, 0);
    session
}

fn bind(
    journey: &mut Journey,
    desk: &mut Desk,
    session: &Value,
    trigger: &str,
    choice: Option<i32>,
) {
    let properties = options(vec![
        ("description", text("Push to talk")),
        ("preferred_trigger", text(trigger)),
    ]);
    let dictionary = Type::Array(Box::new(Type::Entry(
        Box::new(Type::Basic('s')),
        Box::new(Type::Basic('v')),
    )));
    let shortcuts = Value::Array(
        Type::Struct(vec![Type::Basic('s'), dictionary]),
        vec![Value::Struct(vec![text(BINDING), properties])],
    );
    let serial = desk.send(Desk::impl_call(
        SHORTCUTS,
        "BindShortcuts",
        vec![
            request("bind"),
            session.clone(),
            shortcuts,
            text(""),
            options(vec![]),
        ],
    ));
    desk.until(journey, "shortcut permission", |j, _| {
        j.layer("wm-share").is_some()
    });
    if choice == Some(DENY) && trigger == "Up" {
        journey.shot("focused-choice");
    }
    if let Some(column) = choice {
        portalshare::click(journey, column, BUTTON_ROW);
    } else {
        journey.key("Escape");
    }
    let reply = desk.reply(journey, serial);
    let (status, fields) = response(&reply);
    assert_eq!(status, 0, "binding {trigger}: {reply:?}");
    let Some(Value::Array(_, items)) = fields.get("shortcuts") else {
        panic!("no shortcuts: {reply:?}");
    };
    assert!(
        items.iter().any(
            |entry| matches!(entry, Value::Struct(parts) if parts.first() == Some(&text(BINDING)))
        ),
        "{reply:?}"
    );
    desk.until(journey, "permission closed", |j, _| {
        j.layer("wm-share").is_none()
    });
}

#[track_caller]
fn expect_signal(journey: &mut Journey, desk: &mut Desk, session: &Value, name: &str) {
    // Always take the next signal, so any background press or duplicate fails the check.
    let label = format!("{name} at {}", std::panic::Location::caller());
    let message = desk.until_message(journey, &label, |message| {
        message.kind == Kind::Signal && message.interface.as_deref() == Some(SHORTCUTS)
    });
    assert_eq!(message.member.as_deref(), Some(name));
    assert_eq!(message.body[..2], [session.clone(), text(BINDING)]);
}

fn key(journey: &mut Journey, code: u32, down: bool) {
    journey.input(Input::Key { code, down });
    journey.advance(Duration::ZERO);
}

fn assert_silent(journey: &mut Journey, desk: &mut Desk, session: &Value) {
    let serial = desk.send(Desk::impl_call(
        SHORTCUTS,
        "ListShortcuts",
        vec![request("list"), session.clone()],
    ));
    desk.reply(journey, serial);
    let leaked = desk.take(|message| message.interface.as_deref() == Some(SHORTCUTS));
    assert!(leaked.is_none(), "unexpected shortcut: {leaked:?}");
}

#[test]
fn portal_shortcut_focus() {
    let settings = Options {
        size: (1670, 939),
        ..Options::default()
    };
    stilra_journey::run(&FOCUS, settings, |journey| {
        let client = journey.add_client();
        journey.client(client).listen_for_input();
        journey.client(client).create_window(APP, 0x20_60_c0);
        journey.advance(Duration::from_millis(17));
        let owner = journey.window(APP).id;
        assert_eq!(journey.focused(), Some(owner));
        let mut desk = Desk::start(journey);
        desk.wm_portal(journey, env!("CARGO_BIN_EXE_stilra-portal"), &[]);
        desk.add_match(journey, &format!("type='signal',interface='{SHORTCUTS}'"));
        let session = create(journey, &mut desk);

        bind(journey, &mut desk, &session, "Up", Some(DENY));
        assert_eq!(journey.focused(), Some(owner));
        journey.key("Ctrl+Up");
        assert_silent(journey, &mut desk, &session);
        journey.client(client).take_input();
        key(journey, KEY_UP, true);
        assert_eq!(journey.client(client).take_input(), [(KEY_UP, true)]);
        expect_signal(journey, &mut desk, &session, "Activated");

        // A second connection even claiming the very same app ID is not the owner.
        let other = journey.add_client();
        journey.client(other).listen_for_input();
        journey.client(other).create_window(APP, 0x90_30_50);
        journey.advance(Duration::from_millis(17));
        assert!(journey.focused().is_some_and(|id| id != owner));
        expect_signal(journey, &mut desk, &session, "Deactivated");
        key(journey, KEY_UP, false);
        journey.client(other).take_input();
        journey.key("Up");
        assert_eq!(
            journey.client(other).take_input(),
            [(KEY_UP, true), (KEY_UP, false)]
        );
        assert_silent(journey, &mut desk, &session);
        journey.key("Super+d");
        journey.advance(Duration::from_millis(17));
        assert_eq!(journey.focused(), Some(owner));
        journey.client(client).take_input();
        journey.key("Up");
        assert_eq!(
            journey.client(client).take_input(),
            [(KEY_UP, true), (KEY_UP, false)]
        );
        expect_signal(journey, &mut desk, &session, "Activated");
        expect_signal(journey, &mut desk, &session, "Deactivated");

        // Focus-only never granted global access, so rebinding still needs approval.
        // Escape also declines only background access.
        bind(journey, &mut desk, &session, "CTRL+BTN_SIDE", None);
        journey.client(client).take_input();
        key(journey, 29, true);
        journey.button(275, true);
        key(journey, 29, false);
        journey.button(275, false);
        journey.advance(Duration::ZERO);
        assert_eq!(
            journey.client(client).take_input(),
            [(29, true), (275, true), (29, false), (275, false)]
        );
        expect_signal(journey, &mut desk, &session, "Activated");
        expect_signal(journey, &mut desk, &session, "Deactivated");

        bind(journey, &mut desk, &session, "Up", Some(GLOBAL));
        journey.key("Super+2");
        assert_ne!(journey.focused(), Some(owner));
        journey.key("Up");
        expect_signal(journey, &mut desk, &session, "Activated");
        expect_signal(journey, &mut desk, &session, "Deactivated");
        assert_silent(journey, &mut desk, &session);
    });
}

fn pair(session: &Value, second: &str) -> Message {
    let dictionary = Type::Array(Box::new(Type::Entry(
        Box::new(Type::Basic('s')),
        Box::new(Type::Basic('v')),
    )));
    let item = |name, trigger| {
        Value::Struct(vec![
            text(name),
            options(vec![
                ("description", text(name)),
                ("preferred_trigger", text(trigger)),
            ]),
        ])
    };
    let shortcuts = Value::Array(
        Type::Struct(vec![Type::Basic('s'), dictionary]),
        vec![item(BINDING, "Up"), item(second, "Down")],
    );
    Desk::impl_call(
        SHORTCUTS,
        "BindShortcuts",
        vec![
            request("pair"),
            session.clone(),
            shortcuts,
            text(""),
            options(vec![]),
        ],
    )
}

#[test]
fn portal_shortcut_scope() {
    let settings = Options {
        size: (1670, 939),
        ..Options::default()
    };
    stilra_journey::run(&SCOPE, settings, |journey| {
        let client = journey.add_client();
        journey.client(client).create_window(APP, 0x20_60_c0);
        journey.advance(Duration::from_millis(17));
        let mut desk = Desk::start(journey);
        desk.wm_portal(journey, env!("CARGO_BIN_EXE_stilra-portal"), &[]);
        let session = create(journey, &mut desk);

        // A duplicate ID cannot take two different wm verdicts.
        let serial = desk.send(pair(&session, BINDING));
        assert_eq!(response(&desk.reply(journey, serial)).0, 2);

        // A remembered first shortcut and a new one are narrowed together.
        bind(journey, &mut desk, &session, "Up", Some(GLOBAL));
        let serial = desk.send(pair(&session, "mute"));
        desk.until(journey, "two shortcuts", |j, _| {
            j.layer("wm-share").is_some()
        });
        portalshare::click(journey, DENY, BUTTON_ROW + 52);
        let reply = desk.reply(journey, serial);
        assert_eq!(response(&reply).0, 0);
        desk.until(journey, "pair confirmed", |j, _| {
            j.layer("wm-share").is_none()
        });

        // Re-requesting the formerly remembered ID alone must ask again.
        bind(journey, &mut desk, &session, "Up", None);
        journey.key("Super+2");
        journey.key("Up");
        assert_silent(journey, &mut desk, &session);
    });
}
