#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{Alerts, Connectivity::*, Link, LinkEvent, NetworkAlert::*, RETRY_NS, SETTLE_NS};
use stilra_dbus::{
    Kind, Message, Value,
    testing::{FixtureObjects, TestBus},
};
use stilra_network_client::Network;

fn internet(state: stilra_network_api::Connectivity) -> LinkEvent {
    LinkEvent::Connectivity {
        state,
        wireless: true,
    }
}

fn vpn(connected: bool) -> LinkEvent {
    LinkEvent::Active {
        path: "/vpn".into(),
        link: Link::Vpn,
        connected,
    }
}

fn drop_vpn() -> LinkEvent {
    LinkEvent::Removed("/vpn".into())
}

fn start() -> Alerts {
    let mut alerts = Alerts::default();
    alerts.update(&internet(Online), 0);
    alerts.update(&vpn(true), 0);
    alerts.update(&LinkEvent::Ready, 0);
    assert_eq!(alerts.take(0), None);
    alerts
}

#[test]
fn distinguishes_failed_activation_from_established_tunnel_loss_and_resets_on_restart() {
    let mut alerts = start();
    alerts.update(&drop_vpn(), 1);
    alerts.update(&drop_vpn(), 2);
    assert_eq!(alerts.take(SETTLE_NS), None);
    assert_eq!(alerts.take(SETTLE_NS + 1), Some(VpnDisconnected));
    assert_eq!(alerts.deadline(), None);
    alerts.update(&vpn(false), RETRY_NS * 2);
    alerts.update(&drop_vpn(), RETRY_NS * 2);
    assert_eq!(alerts.take(RETRY_NS * 2 + SETTLE_NS), Some(VpnFailed));
    alerts.update(&vpn(true), RETRY_NS * 3);
    assert_eq!(alerts.take(RETRY_NS * 3), Some(VpnConnected));
    alerts.update(&drop_vpn(), RETRY_NS * 3);
    alerts.update(&LinkEvent::Reset, RETRY_NS * 3);
    alerts.update(&vpn(true), RETRY_NS * 3);
    alerts.update(&LinkEvent::Ready, RETRY_NS * 3);
    assert_eq!(alerts.take(RETRY_NS * 4), None);
    assert_eq!(alerts.deadline(), None);
}

#[test]
fn ignores_brief_handoffs_and_coalesces_vpn_and_internet_outages_in_either_order() {
    let mut alerts = start();
    for state in [Offline, Connecting, Online] {
        alerts.update(&internet(state), 1);
    }
    assert_eq!(alerts.deadline(), None);
    alerts.update(&drop_vpn(), 2);
    alerts.update(&vpn(true), 3);
    assert_eq!(alerts.take(SETTLE_NS + 3), None);
    assert_eq!(alerts.deadline(), None);
    for events in [
        [drop_vpn(), internet(Offline)],
        [internet(Offline), drop_vpn()],
    ] {
        let mut alerts = start();
        for (now, event) in (1..).zip(events) {
            alerts.update(&event, now);
        }
        assert_eq!(alerts.take(SETTLE_NS + 2), Some(InternetDisconnected));
        assert_eq!(alerts.deadline(), None);
        alerts.update(&internet(Connecting), SETTLE_NS + 3);
        alerts.update(&internet(Offline), SETTLE_NS + 4);
        assert_eq!(alerts.deadline(), None);
        alerts.update(&internet(Connecting), RETRY_NS * 2);
        alerts.update(&internet(Offline), RETRY_NS * 2);
        assert_eq!(alerts.take(RETRY_NS * 2 + SETTLE_NS), Some(InternetFailed));
    }
}

#[test]
fn manual_radio_switch_sleep_and_delayed_vpn_teardown_stay_quiet() {
    for event in [
        LinkEvent::Connectivity {
            state: Offline,
            wireless: false,
        },
        LinkEvent::Manual(Link::Internet, None),
        internet(Disabled),
    ] {
        let mut alerts = start();
        alerts.update(&internet(Offline), 1);
        alerts.update(&event, 2);
        alerts.update(&drop_vpn(), 3);
        assert_eq!(alerts.deadline(), None);
    }
    let mut alerts = start();
    alerts.update(&LinkEvent::Manual(Link::Vpn, Some("/vpn".into())), 1);
    alerts.update(&drop_vpn(), RETRY_NS);
    assert_eq!(alerts.deadline(), None);
}

#[test]
fn honors_external_disconnect_reasons_and_reports_a_rejected_ethernet_activation() {
    let bus = TestBus::start().expect("service test requires a private D-Bus daemon");
    let mut nm = bus.peer();
    let name = "org.freedesktop.NetworkManager";
    let serial = nm.bus.request_name(name, 0).unwrap();
    nm.reply(serial);
    let mut client = bus.peer();
    let mut network = Network::attach(&mut client.bus).unwrap();
    while network.link_events().is_empty() {
        let mut message = client.receive(|_| true);
        network.dispatch(&mut client.bus, &mut message).unwrap();
    }
    let mut objects = FixtureObjects::new("/org/freedesktop");
    let root = "/org/freedesktop/NetworkManager";
    let active = "org.freedesktop.NetworkManager.Connection.Active";
    let device = "org.freedesktop.NetworkManager.Device";
    objects.insert(
        root,
        name,
        [
            ("State", Value::U32(70)),
            ("WirelessEnabled", Value::Bool(true)),
        ],
    );
    objects.insert(
        "/vpn",
        active,
        [("Vpn", Value::Bool(true)), ("State", Value::U32(2))],
    );
    objects.insert("/eth", device, []);
    objects.insert("/eth", "org.freedesktop.NetworkManager.Device.Wired", []);
    let call = nm.receive(|msg| msg.member.as_deref() == Some("GetManagedObjects"));
    let mut alerts = Alerts::default();
    let mut send = |network: &mut Network,
                    client: &mut stilra_dbus::testing::ScriptedPeer,
                    msg: Message,
                    now| {
        let kind = msg.kind;
        nm.bus.send(msg).unwrap();
        loop {
            let mut message = client.receive(|msg| msg.kind == kind);
            network.dispatch(&mut client.bus, &mut message).unwrap();
            if !network.link_events().is_empty() {
                for event in network.link_events() {
                    alerts.update(event, now);
                }
                return alerts.deadline();
            }
        }
    };
    assert_eq!(
        send(&mut network, &mut client, objects.reply(&call).unwrap(), 0),
        None
    );
    let loss = objects.set("/vpn", active, "State", Value::U32(3)).unwrap();
    assert!(send(&mut network, &mut client, loss, 1).is_some());
    let manual = Message::signal(
        "/vpn",
        active,
        "StateChanged",
        vec![Value::U32(3), Value::U32(2)],
    );
    assert_eq!(send(&mut network, &mut client, manual, 2), None);
    let loss = objects
        .set(root, name, "Connectivity", Value::U32(3))
        .unwrap();
    assert!(send(&mut network, &mut client, loss, 3).is_some());
    let manual = Message::signal(
        "/eth",
        device,
        "StateChanged",
        vec![Value::U32(110), Value::U32(100), Value::U32(39)],
    );
    assert_eq!(send(&mut network, &mut client, manual, 4), None);
    network.toggle_ethernet(&mut client.bus).unwrap();
    let call = nm.receive(|msg| msg.kind == Kind::Call);
    assert_eq!(call.member.as_deref(), Some("ActivateConnection"));
    let reply = call.error(
        "org.freedesktop.NetworkManager.ConnectionFailed",
        "private network",
    );
    nm.bus.send(reply).unwrap();
    let mut message = client.receive(|msg| msg.kind == Kind::Error);
    network.dispatch(&mut client.bus, &mut message).unwrap();
    for event in network.link_events() {
        alerts.update(event, RETRY_NS);
    }
    assert_eq!(alerts.take(RETRY_NS + SETTLE_NS), Some(InternetFailed));
}
