use super::*;

#[test]
fn names_follow_nickname_then_directory_then_announced_then_short_id() {
    let mut fake = standard();
    fake.names
        .insert("10.1.0.2".parse().unwrap(), ("ann-pc".into(), Via::NetBios));
    fake.names
        .insert("10.1.0.3".parse().unwrap(), ("bob-mac".into(), Via::Mdns));
    let mut net = network();
    let mut live = allowed();
    let now = Moment::now();
    let nick = nicknames(&[("3333333333", "Bob (nick)")]);
    let peers = live.peers(&mut fake, &net, local(), &nick, now).unwrap();
    let name = |id: &str| peers.list.iter().find(|p| p.id == id).unwrap().name.clone();
    assert_eq!(
        (name("2222222222").text.as_str(), name("2222222222").source),
        ("ann-pc", Source::Announced(Via::NetBios))
    );
    assert_eq!(
        (name("3333333333").text.as_str(), name("3333333333").source),
        ("Bob (nick)", Source::Nickname)
    );
    assert_eq!(
        (name("4444444444").text.as_str(), name("4444444444").source),
        ("444444", Source::Id)
    );
    // Nicknamed devices are never asked.
    assert!(
        fake.asked
            .iter()
            .flatten()
            .all(|ip| *ip != "10.1.0.3".parse::<IpAddr>().unwrap())
    );

    // A directory name outranks what the device announces.
    net.devices = Some(vec![Device {
        id: "2222222222".into(),
        name: "Ann's laptop".into(),
        addresses: vec!["10.1.0.2".into()],
        ..Device::default()
    }]);
    let peers = live
        .peers(&mut fake, &net, local(), &Nicknames::default(), now)
        .unwrap();
    assert_eq!(peers.list.len(), 1, "a directory defines the member list");
    assert_eq!(peers.list[0].name.source, Source::Directory);
}

#[test]
fn the_discovered_name_ignores_the_nickname_even_after_the_directory_was_presented() {
    let mut net = network();
    net.devices = Some(vec![Device {
        id: "2222222222".into(),
        name: "Ann's laptop".into(),
        addresses: vec!["10.1.0.2".into()],
        ..Device::default()
    }]);
    let nick = nicknames(&[("2222222222", "Ann (office)")]);
    for _ in 0..2 {
        super::super::present(&mut net, &nick);
    }
    let peers = allowed()
        .peers(&mut standard(), &net, local(), &nick, Moment::now())
        .unwrap();
    let peer = &peers.list[0];
    assert_eq!(
        (peer.name.text.as_str(), peer.name.source),
        ("Ann (office)", Source::Nickname)
    );
    assert_eq!(
        (peer.discovered.text.as_str(), peer.discovered.source),
        ("Ann's laptop", Source::Directory)
    );
}

#[test]
fn lookups_back_off_and_are_not_repeated_every_refresh() {
    let mut fake = standard();
    fake.names
        .insert("10.1.0.2".parse().unwrap(), ("ann-pc".into(), Via::NetBios));
    let mut live = allowed();
    let start = Moment::now();
    for tick in 0..30u64 {
        let now = start + Duration::from_secs(tick * 2);
        live.peers(&mut fake, &network(), local(), &Nicknames::default(), now)
            .unwrap();
    }
    let asked = |ip: &str| {
        fake.asked
            .iter()
            .flatten()
            .filter(|a| **a == ip.parse::<IpAddr>().unwrap())
            .count()
    };
    assert_eq!(
        asked("10.1.0.2"),
        1,
        "a found name is cached for its lifetime"
    );
    assert!(
        asked("10.1.0.4") <= 6,
        "a silent device backs off: {}",
        asked("10.1.0.4")
    );
    assert!(asked("10.1.0.4") >= 2);
}

#[test]
fn at_most_a_few_devices_are_asked_per_refresh() {
    let mut fake = Fake::default();
    let entries: Vec<_> = (0..12u64)
        .map(|n| seen(0x1000000000 + n, &format!("10.1.1.{}", n + 1)))
        .collect();
    fake.neighbors = Some(entries);
    let mut live = allowed();
    live.peers(
        &mut fake,
        &network(),
        local(),
        &Nicknames::default(),
        Moment::now(),
    )
    .unwrap();
    assert_eq!(fake.asked.len(), 1);
    assert_eq!(fake.asked[0].len(), LOOKUPS_PER_TICK);
}

#[test]
fn rows_are_ordered_by_name_then_id_not_by_address() {
    let mut fake = standard();
    fake.names
        .insert("10.1.0.4".parse().unwrap(), ("Alpha".into(), Via::Llmnr));
    fake.names
        .insert("10.1.0.2".parse().unwrap(), ("zulu".into(), Via::Llmnr));
    let peers = allowed()
        .peers(
            &mut fake,
            &network(),
            local(),
            &Nicknames::default(),
            Moment::now(),
        )
        .unwrap();
    let order: Vec<_> = peers.list.iter().map(|p| p.name.text.as_str()).collect();
    assert_eq!(order, ["333333", "Alpha", "zulu"]);
}

#[test]
fn nothing_is_reported_without_a_connected_interface_or_a_readable_cache() {
    let mut live = allowed();
    let now = Moment::now();
    let mut net = network();
    let mut fake = standard();
    fake.neighbors = None;
    assert!(
        live.peers(&mut fake, &net, local(), &Nicknames::default(), now)
            .is_none()
    );
    let mut fake = standard();
    net.connected = false;
    assert!(
        live.peers(&mut fake, &net, local(), &Nicknames::default(), now)
            .is_none()
    );
    net.connected = true;
    net.interface = None;
    assert!(
        live.peers(&mut fake, &net, local(), &Nicknames::default(), now)
            .is_none()
    );
    net.interface = Some("zt1".into());
    net.id = "not-an-id".into();
    assert!(
        live.peers(&mut fake, &net, local(), &Nicknames::default(), now)
            .is_none()
    );
    let empty = Fake {
        neighbors: Some(vec![]),
        ..Fake::default()
    };
    let mut empty = empty;
    net.id = NWID.into();
    let peers = live
        .peers(&mut empty, &net, local(), &Nicknames::default(), now)
        .unwrap();
    assert!(peers.list.is_empty() && !peers.metrics);
}

#[test]
fn nicknames_rewrite_directory_rows_and_clearing_restores_the_directory_name() {
    let mut net = network();
    net.devices = Some(vec![
        Device {
            id: "2222222222".into(),
            name: "Ann's laptop".into(),
            ..Device::default()
        },
        Device {
            id: "3333333333".into(),
            name: "3333333333".into(),
            ..Device::default()
        },
    ]);
    let mut nick = nicknames(&[("2222222222", "Mum")]);
    let mut shown = net.clone();
    present(&mut shown, &nick);
    let devices = shown.devices.as_ref().unwrap();
    assert_eq!(
        (devices[0].name.as_str(), devices[0].name_source),
        ("Mum", Source::Nickname)
    );
    assert_eq!(
        (devices[1].name.as_str(), devices[1].name_source),
        ("3333333333", Source::Id)
    );
    nick.set("2222222222", None).unwrap_or_default();
    let mut restored = net;
    present(&mut restored, &Nicknames::default());
    let devices = restored.devices.as_ref().unwrap();
    assert_eq!(
        (devices[0].name.as_str(), devices[0].name_source),
        ("Ann's laptop", Source::Directory)
    );
}

#[test]
fn nothing_contacts_other_members_until_probing_is_enabled() {
    let mut fake = standard();
    fake.names
        .insert("10.1.0.2".parse().unwrap(), ("ann-pc".into(), Via::NetBios));
    let mut live = Live::default();
    let start = Moment::now();
    for tick in 0..20u64 {
        let now = start + Duration::from_secs(tick * 2);
        let peers = live
            .peers(&mut fake, &network(), local(), &Nicknames::default(), now)
            .unwrap();
        assert!(peers.list.iter().all(|p| p.reach.is_none()));
        assert!(peers.list.iter().all(|p| p.name.source == Source::Id));
        // The passive reads still work.
        assert_eq!(peers.list.len(), 3);
        assert!(peers.metrics);
    }
    assert!(fake.probed.is_empty() && fake.asked.is_empty());
}

#[test]
fn indexed_names_keep_the_first_directory_record_and_skip_probes_for_named_members() {
    let mut fake = standard();
    let mut net = network();
    net.devices = Some(
        ["first", "duplicate"]
            .map(|name| Device {
                id: "2222222222".into(),
                name: name.into(),
                addresses: vec!["10.1.0.2".into()],
                ..Device::default()
            })
            .to_vec(),
    );
    let by_id = candidates(&mut fake, &net, mac::network(&net.id).unwrap(), None).unwrap();
    assert_eq!(by_id.len(), 1);
    assert_eq!(by_id[&0x2222222222].directory, Some("first"));
    let peers = allowed()
        .peers(
            &mut fake,
            &net,
            local(),
            &Nicknames::default(),
            Moment::now(),
        )
        .unwrap();
    assert_eq!(peers.list[0].name.text, "first");
    assert!(fake.asked.is_empty());
}
