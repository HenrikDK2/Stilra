//! Tray items registered over the StatusNotifier protocol reach the rail: an active item
//! shows its pixmap, a passive one stays hidden, a disconnected one leaves.

use stilra_dbus::testing::{ScriptedPeer, TestBus};
use stilra_dbus::{Kind, Message, Type, Value};
use stilra_journey::frame::Rect;
use stilra_journey::panel::panel_control;
use stilra_journey::{Frame, Journey, Meta, Options, Pixels};

const PANEL_TRAY: Meta = Meta {
    name: "panel_tray",
    risk: "the panel hosts no watcher, shows a passive item, never paints an active item's \
           pixmap, keeps a departed item, ignores a refused click, or treats a pending tray \
           submenu as a parent",
    doc: "docs/usage/panel.md#tray",
    paths: &["packages/stilra-panel/main", "libs/services/tray"],
    replaces: "python journey panel_tray.py (registration, passive hiding and disconnect; \
                column layouts, tooltips and tray order not yet ported)",
    ..Meta::DEFAULT
};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "/StatusNotifierItem";
const MAGENTA: [u8; 3] = [255, 0, 255];
const CYAN: [u8; 3] = [0, 170, 255];
const GREEN: [u8; 3] = [0, 220, 100];
const RAIL: Rect = [0, 100, 72, 640];

/// Whether any pixel of the rail is `color`, give or take edge filtering.
fn shows(frame: &Frame, color: [u8; 3]) -> bool {
    frame
        .pixels(RAIL)
        .any(|(_, _, pixel): (i32, i32, [u8; 3])| stilra_journey::frame::distance(pixel, color) < 6)
}

fn properties(id: &str, status: &str, color: [u8; 3]) -> Value {
    let pixel = [255, color[0], color[1], color[2]];
    let bytes = (0..256).flat_map(|_| pixel).map(Value::Byte).collect();
    let icon = Value::Struct(vec![
        Value::I32(16),
        Value::I32(16),
        Value::Array(Type::Basic('y'), bytes),
    ]);
    let icons = Type::Struct(vec![
        Type::Basic('i'),
        Type::Basic('i'),
        Type::Array(Box::new(Type::Basic('y'))),
    ]);

    Value::dict_sv([
        ("Menu".into(), Value::Path("/Menu".into())),
        ("Id".to_owned(), Value::String(id.to_owned())),
        ("Status".to_owned(), Value::String(status.to_owned())),
        ("IconPixmap".to_owned(), Value::Array(icons, vec![icon])),
    ])
}

/// Serves the case until the panel owns the watcher name.
fn watcher_ready(journey: &mut Journey, peer: &mut ScriptedPeer) {
    journey.until("the panel to host the watcher", |_| {
        let serial = peer
            .bus
            .send(Message::call(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "NameHasOwner",
                vec![Value::String(WATCHER.to_owned())],
            ))
            .expect("ask the bus");
        let reply = peer.receive(|message| message.reply_serial == Some(serial));

        reply.body == [Value::Bool(true)]
    });
}

/// Registers an item from `peer` and answers the panel's property request.
fn register(peer: &mut ScriptedPeer, properties: Value) {
    let serial = peer
        .bus
        .send(Message::call(
            WATCHER,
            "/StatusNotifierWatcher",
            WATCHER,
            "RegisterStatusNotifierItem",
            vec![Value::String(ITEM.to_owned())],
        ))
        .expect("send the registration");
    let reply = peer.receive(|message| message.reply_serial == Some(serial));
    assert_eq!(reply.kind, Kind::Return, "registration: {:?}", reply.body);
    let request = peer.receive(|message| message.member.as_deref() == Some("GetAll"));
    peer.bus
        .send(request.reply(vec![properties]))
        .expect("answer GetAll");
}

fn menu_call(journey: &mut Journey, peer: &mut ScriptedPeer, method: &str, page: i32) -> Message {
    let mut call = None;
    journey.until(&format!("{method} for {page}"), |_| {
        call = peer
            .bus
            .poll_read()
            .unwrap()
            .into_iter()
            .find(|m| m.member.as_deref() == Some(method));
        call.is_some()
    });
    let request = call.unwrap();
    assert_eq!(request.body[0], Value::I32(page), "{method}");
    request
}

fn requested_layout(journey: &mut Journey, peer: &mut ScriptedPeer, page: i32) -> Message {
    let show = menu_call(journey, peer, "AboutToShow", page);
    peer.bus.send(show.reply(vec![Value::Bool(false)])).unwrap();
    menu_call(journey, peer, "GetLayout", page)
}

fn send_layout(peer: &mut ScriptedPeer, layout: &Message, page: i32) {
    let rows = [(1, "First"), (2, "Second")].map(|(id, label)| {
        Value::Variant(Box::new(Value::Struct(vec![
            Value::I32(page * 10 + id),
            Value::dict_sv([
                ("label".into(), Value::String(label.into())),
                ("children-display".into(), Value::String("submenu".into())),
            ]),
            Value::Array(Type::Basic('v'), vec![]),
        ])))
    });
    let root = Value::Struct(vec![
        Value::I32(page),
        Value::dict_sv([]),
        Value::Array(Type::Basic('v'), rows.into()),
    ]);
    peer.bus
        .send(layout.reply(vec![Value::U32(1), root]))
        .unwrap();
}

fn open_page(journey: &mut Journey, peer: &mut ScriptedPeer, frame: &Frame, page: i32, x: i32) {
    let layout = requested_layout(journey, peer, page);
    send_layout(peer, &layout, page);
    journey.until_frame("the requested menu page", |f| {
        stilra_journey::frame::max_difference(f, frame, [x, 560, 140, 236]) > 50
    });
}

/// A slow first submenu must not become the parent of a faster sibling.
fn switch_pending_submenu(journey: &mut Journey, peer: &mut ScriptedPeer, frame: &Frame) {
    let (x, y, _) = frame
        .pixels(RAIL)
        .find(|&(_, _, pixel): &(i32, i32, [u8; 3])| {
            stilra_journey::frame::distance(pixel, MAGENTA) < 6
        })
        .unwrap();
    stilra_journey::panel::click(journey, (x + 4, y + 4), 273);
    open_page(journey, peer, frame, 0, 76);
    journey.key("Home");
    journey.key("Right");
    let delayed = requested_layout(journey, peer, 1);
    journey.key("End");
    journey.key("Right");
    open_page(journey, peer, frame, 2, 188);
    send_layout(peer, &delayed, 1);

    // The next row must still belong to Second after First's late reply.
    journey.key("End");
    journey.key("Right");
    open_page(journey, peer, frame, 22, 300);
    journey.shot("nested");
    journey.key("Left");
    let second = requested_layout(journey, peer, 2);
    send_layout(peer, &second, 2);
    journey.key("Left");
    let root = requested_layout(journey, peer, 0);
    send_layout(peer, &root, 0);
    journey.until_frame("return to the root menu", |f| {
        stilra_journey::frame::max_difference(f, frame, [196, 560, 300, 236]) < 40
    });
}

/// An app without a primary action refuses the click. The panel then opens its menu, after it
/// offered a token to bring a window forward with.
fn refuse_a_click(journey: &mut Journey, peer: &mut ScriptedPeer, frame: &Frame) {
    let (x, y, _) = frame
        .pixels(RAIL)
        .find(|&(_, _, pixel): &(i32, i32, [u8; 3])| {
            stilra_journey::frame::distance(pixel, MAGENTA) < 6
        })
        .unwrap();
    stilra_journey::panel::click(journey, (x + 4, y + 4), 272);
    let mut calls = Vec::new();
    journey.until("the click to reach the app", |_| {
        let messages = peer.bus.poll_read().unwrap();
        calls.extend(messages.into_iter().filter(|m| m.kind == Kind::Call));
        calls
            .iter()
            .any(|call| call.member.as_deref() == Some("Activate"))
    });
    assert_eq!(
        calls[0].member.as_deref(),
        Some("ProvideXdgActivationToken")
    );
    let [Value::String(token)] = calls[0].body.as_slice() else {
        panic!("no token: {:?}", calls[0].body);
    };
    assert!(!token.is_empty());

    for call in calls {
        let unknown = call.error("org.freedesktop.DBus.Error.UnknownMethod", "no such method");
        peer.bus.send(unknown).unwrap();
    }

    open_page(journey, peer, frame, 0, 76);
    journey.key("Escape");
    journey.until_frame("the menu to close", |f| {
        stilra_journey::frame::max_difference(f, frame, [76, 560, 140, 236]) < 40
    });
}

#[test]
fn panel_tray() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&PANEL_TRAY, options, |journey: &mut Journey| {
        // Inside the case: `run` re-execs the test, which would orphan a bus started before it.
        let bus = TestBus::start().expect("the tray case needs dbus-daemon");
        let address = bus.address().to_owned();
        journey.launch_env(
            env!("CARGO_BIN_EXE_stilra-panel"),
            &[],
            &[
                ("DBUS_SESSION_BUS_ADDRESS", &address),
                // The tray starts only inside a Stilra session.
                ("STILRA_SESSION", "1"),
            ],
        );
        journey.until("the panel", |j| j.layer("panel").is_some());
        journey.until_frame("an empty rail", |f| !shows(f, MAGENTA));

        let mut first = bus.peer();
        watcher_ready(journey, &mut first);
        register(&mut first, properties("journey-tray", "Active", MAGENTA));
        journey.until_frame("the active item's pixmap", |f| shows(f, MAGENTA));

        // A passive item registers first, an active one after it: when the active one
        // shows, the passive one has had its turn and stays hidden.
        let mut passive = bus.peer();
        register(
            &mut passive,
            properties("journey-passive", "Passive", GREEN),
        );
        let mut second = bus.peer();
        register(&mut second, properties("journey-second", "Active", CYAN));
        let both = journey.until_frame("the second active item", |f| shows(f, CYAN));
        assert!(shows(&both, MAGENTA), "the first item stays");
        assert!(!shows(&both, GREEN), "a passive item stays hidden");

        // The owner leaves: its item goes, the other stays.
        drop(second);
        let gone = journey.until_frame("the departed item to leave", |f| !shows(f, CYAN));
        assert!(shows(&gone, MAGENTA), "the remaining item stays");
        refuse_a_click(journey, &mut first, &gone);
        switch_pending_submenu(journey, &mut first, &gone);
    });
}

stilra_journey::catalog!(PANEL_TRAY);
