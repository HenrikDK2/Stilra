use super::*;

#[test]
fn device_keys_are_canonical() {
    for text in [
        "zt:89e92ceee5",
        "mac:02:11:22:33:44:55",
        "ip:192.0.2.7",
        "ip:fd00::1",
    ] {
        assert_eq!(Device::parse(text).unwrap().to_string(), text);
    }

    for text in [
        "zt:89E92CEEE5",
        "zt:89e92ceee",
        "mac:01:11:22:33:44:55",
        "mac:00:00:00:00:00:00",
        "ip:192.0.2.007",
        "account:anna-k7f3",
        "zt89e92ceee5",
    ] {
        assert_eq!(Device::parse(text), None, "{text}");
    }
    assert!(!Device::parse("ip:192.0.2.7").unwrap().pinnable());
}

#[test]
fn pins_hold_only_hardware_or_node_identities() {
    let mut pins = Pins::new();
    pins.insert(
        "anna-k7f3".into(),
        vec![
            Device::ZeroTier(0x89e92ceee5),
            Device::Mac([2, 0, 0, 0, 0, 1]),
        ],
    );
    let text = encode_pins(&pins).unwrap();
    assert_eq!(decode_pins(text.as_bytes()), Some(pins.clone()));
    pins.insert(
        "bob-2222".into(),
        vec![Device::Ip("192.0.2.1".parse().unwrap())],
    );
    assert!(encode_pins(&pins).is_none());
    pins.insert("bob-2222".into(), vec![]);
    assert!(encode_pins(&pins).is_none());
    assert!(decode_pins(b"{\"root\":[\"mac:02:00:00:00:00:01\"]}").is_none());
}

#[expect(
    clippy::redundant_clone,
    reason = "perf-ok: security code left unchanged; clone kept as reviewed"
)]
#[test]
fn bans_round_trip_and_only_devices_are_banned() {
    let bans = Bans {
        banned: vec![Entry {
            key: "zt:89e92ceee5".into(),
            reason: Reason::Lockout,
            at: 10,
            owner: Some(1000),
        }],
        strikes: vec![Entry {
            key: "account:anna-k7f3".into(),
            reason: Reason::Lockout,
            at: 5,
            owner: None,
        }],
    };
    let text = bans.encode().unwrap();
    assert_eq!(Bans::decode(text.as_bytes()), Some(bans.clone()));
    assert!(bans.is_banned(&Device::ZeroTier(0x89e92ceee5)));
    assert!(bans.banned[0].visible_to(1000) && !bans.banned[0].visible_to(1001));
    assert!(bans.strikes[0].visible_to(1001));
    assert!(Bans::decode(text.replace("1000", "-1").as_bytes()).is_none());
    let mut bad = bans.clone();
    bad.banned[0].key = "account:anna-k7f3".into();
    assert!(bad.encode().is_none());
    assert!(Bans::decode(text.replace("lockout", "other").as_bytes()).is_none());
}

#[test]
fn only_a_waiting_device_can_be_allowed() {
    let node = Device::ZeroTier(0x89_e92c_eee5);
    let waiting: Pins = [("anna-k7f3".into(), vec![node])].into();
    assert!(waits(&waiting, "anna-k7f3", node));
    assert!(!waits(&waiting, "bob-2222", node));
    assert!(!waits(
        &waiting,
        "anna-k7f3",
        Device::Mac([2, 0, 0, 0, 0, 1])
    ));
}
