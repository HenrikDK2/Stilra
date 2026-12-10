//! Tray items registered over the StatusNotifier protocol reach the rail: an active item
//! shows its pixmap, a passive one stays hidden, a disconnected one leaves.

use stilra_dbus::testing::{ScriptedPeer, TestBus};
use stilra_dbus::{Kind, Message, Type, Value};
use stilra_journey::frame::Rect;
use stilra_journey::panel::panel_control;
use stilra_journey::{Clock, Frame, Journey, Meta, Options, Pixels};

const PANEL_TRAY: Meta = Meta {
    name: "panel_tray",
    risk: "the panel hosts no watcher, shows a passive item, never paints an active item's \
           pixmap, or keeps an item after its owner disconnects",
    doc: "docs/behavior/behavior-panel.md#tray-and-status-layout",
    paths: &["packages/panel/panel", "libs/services/tray"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/panel_tray.py (registration, passive hiding and disconnect; \
                column layouts, tooltips, menus and tray order not yet ported)",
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
            env!("CARGO_BIN_EXE_panel"),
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
    });
}

stilra_journey::catalog!(PANEL_TRAY);
