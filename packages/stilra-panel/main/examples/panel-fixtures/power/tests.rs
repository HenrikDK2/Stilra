use super::*;
use stilra_dbus::testing::{ScriptedPeer, TestBus};

fn call(
    service: &mut dyn Service,
    peer: &mut ScriptedPeer,
    caller: &mut ScriptedPeer,
    request: Message,
) -> Message {
    let serial = caller.bus.send(request).unwrap();
    let msg = peer.receive(|msg| msg.kind == Kind::Call);
    service.handle(&mut peer.bus, &msg);
    caller.reply(serial)
}

#[test]
fn charge_and_brightness_commands_update_reported_state() {
    let bus = TestBus::start().expect("power test requires a private D-Bus daemon");
    let mut peer = bus.peer();
    for name in [UPOWER, LOGIND] {
        let serial = peer.bus.request_name(name, 0).unwrap();
        peer.reply(serial);
    }

    let mut caller = bus.peer();
    let mut battery = Battery::new(72.);
    for (percent, level) in [(10., 4), (70., 1)] {
        call(
            &mut battery,
            &mut peer,
            &mut caller,
            Message::call(
                UPOWER,
                POWER_ROOT,
                TEST,
                "Update",
                vec![
                    Value::Bool(true),
                    Value::U32(2),
                    Value::Double(percent),
                    Value::I64(60),
                    Value::I64(0),
                ],
            ),
        );
        let snapshot = call(
            &mut battery,
            &mut peer,
            &mut caller,
            Message::call(
                UPOWER,
                DISPLAY,
                "org.freedesktop.DBus.Properties",
                "GetAll",
                vec![string(DEVICE)],
            ),
        );
        let dict = snapshot.body[0].as_dict_sv().unwrap();
        assert!(matches!(dict["WarningLevel"],Value::U32(value) if *value==level));
        assert!(matches!(dict["Percentage"],Value::Double(value) if *value==percent));
    }

    let mut login = Login {
        backlight: bus.sandbox().join("brightness"),
        maximum: 7,
    };
    std::fs::write(&login.backlight, login.value(1)).unwrap();
    call(
        &mut login,
        &mut peer,
        &mut caller,
        Message::call(
            LOGIND,
            SESSION,
            "org.freedesktop.login1.Session",
            "SetBrightness",
            vec![string("backlight"), string("panel"), Value::U32(2)],
        ),
    );
    assert_eq!(std::fs::read_to_string(&login.backlight).unwrap(), "002");
}

#[test]
fn aggregate_readiness_waits_for_matching_name_replies() {
    use crate::{Peer, PowerReady};
    let bus = TestBus::start().expect("power test requires a private D-Bus daemon");
    let mut caller = bus.peer();
    let mut peers = Vec::new();
    let mut replies = Vec::new();
    let services: [Box<dyn Service>; 2] = [
        Box::new(Battery::new(72.)),
        Box::new(Login {
            backlight: bus.sandbox().join("brightness"),
            maximum: 7,
        }),
    ];
    for service in services {
        let mut peer = bus.peer();
        let serial = peer
            .bus
            .request_name(service.bus_name().unwrap(), 0)
            .unwrap();
        replies.push(peer.reply(serial));
        peers.push(Peer {
            bus: peer.bus,
            service,
            name_request: Some(serial),
        });
    }

    let mut ready = PowerReady::new(&peers);
    let unrelated = caller.bus.request_name("org.example.Other", 0).unwrap();
    let mut unrelated = caller.reply(unrelated);
    unrelated.reply_serial = Some(peers[0].name_request.unwrap() + 1);
    assert_eq!(peers[0].claim(&unrelated, &mut ready).unwrap(), None);
    assert_eq!(
        peers[1].claim(&replies[1], &mut ready).unwrap(),
        Some(false)
    );
    assert_eq!(peers[1].claim(&replies[1], &mut ready).unwrap(), None);
    assert_eq!(peers[0].claim(&replies[0], &mut ready).unwrap(), Some(true));
}
