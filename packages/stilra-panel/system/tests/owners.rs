//! Exercise the same owner sequence on a private bus for all three panel snapshots.
use stilra_bluetooth::Bluetooth;
use stilra_dbus::{
    ALLOW_REPLACEMENT, Kind, Message, REPLACE_EXISTING, Service, Value,
    testing::{FixtureObjects, ScriptedPeer, TestBus},
};
use stilra_network_client::Network;
use stilra_upower::BatteryMonitor;

fn claim(peer: &mut ScriptedPeer, name: &str) {
    let serial = peer
        .bus
        .request_name(name, ALLOW_REPLACEMENT | REPLACE_EXISTING)
        .unwrap();
    assert!(matches!(
        peer.reply(serial).body.as_slice(),
        [Value::U32(1)]
    ));
}

fn refresh<S: Service<Event = bool>>(service: &mut S, client: &mut ScriptedPeer) {
    loop {
        let mut message = client.receive(|_| true);
        if service.on_message(&mut client.bus, &mut message).unwrap() {
            return;
        }
    }
}

fn requests(peer: &mut ScriptedPeer, objects: &FixtureObjects, count: usize) -> Vec<Message> {
    (0..count)
        .map(|_| {
            let call = peer.receive(|message| message.kind == Kind::Call);
            objects.reply(&call).unwrap()
        })
        .collect()
}

fn replacement<S: Service<Event = bool>>(
    name: &str,
    count: usize,
    snapshot: impl Fn(bool) -> FixtureObjects,
    state: impl Fn(&S) -> Option<bool>,
) {
    let bus = TestBus::start();

    if !stilra_test::needs(
        "panel-system owners",
        "dbus-daemon",
        stilra_test::needs::check::some(&bus, "dbus-daemon did not start"),
    ) {
        return;
    }

    let bus = bus.unwrap();
    let mut first = bus.peer();
    claim(&mut first, name);
    let mut client = bus.peer();
    let mut service = S::attach_bus(&mut client.bus).unwrap();
    refresh(&mut service, &mut client);
    for reply in requests(&mut first, &snapshot(true), count) {
        first.bus.send(reply).unwrap();
        refresh(&mut service, &mut client);
    }
    assert_eq!(state(&service), Some(true));

    // A replacement discards the old snapshot before the new replies arrive.
    let mut slow = bus.peer();
    claim(&mut slow, name);
    refresh(&mut service, &mut client);
    assert_eq!(state(&service), None);
    let delayed = requests(&mut slow, &snapshot(true), count);

    let mut current = bus.peer();
    claim(&mut current, name);
    refresh(&mut service, &mut client);
    for reply in requests(&mut current, &snapshot(false), count) {
        current.bus.send(reply).unwrap();
        refresh(&mut service, &mut client);
    }
    assert_eq!(state(&service), Some(false));

    for reply in delayed {
        let serial = reply.reply_serial.unwrap();
        slow.bus.send(reply).unwrap();
        let mut message = client.reply(serial);
        assert!(!service.on_message(&mut client.bus, &mut message).unwrap());
    }
    assert_eq!(state(&service), Some(false));
}

#[test]
fn bluetooth_rejects_the_previous_owners_snapshot() {
    replacement(
        "org.bluez",
        1,
        |powered| {
            let mut objects = FixtureObjects::new("/");
            objects.insert(
                "/adapter",
                "org.bluez.Adapter1",
                [("Powered", Value::Bool(powered))],
            );
            objects
        },
        |service: &Bluetooth| service.current().map(|state| state.powered),
    );
}

#[test]
fn network_rejects_the_previous_owners_snapshot() {
    const NAME: &str = "org.freedesktop.NetworkManager";
    replacement(
        NAME,
        1,
        |enabled| {
            let mut objects = FixtureObjects::new("/org/freedesktop");
            objects.insert(
                "/org/freedesktop/NetworkManager",
                NAME,
                [("WirelessEnabled", Value::Bool(enabled))],
            );
            objects
        },
        |service: &Network| service.current().map(|state| state.wifi_enabled),
    );
}

#[test]
fn battery_rejects_both_delayed_property_replies() {
    const NAME: &str = "org.freedesktop.UPower";
    replacement(
        NAME,
        2,
        |external| {
            let mut objects = FixtureObjects::new("/");
            objects.insert(
                "/org/freedesktop/UPower",
                NAME,
                [("OnBattery", Value::Bool(!external))],
            );
            objects.insert(
                "/org/freedesktop/UPower/devices/DisplayDevice",
                "org.freedesktop.UPower.Device",
                [("Percentage", Value::Double(66.0))],
            );
            objects
        },
        |service: &BatteryMonitor| service.current().and_then(|state| state.external_power),
    );
}
