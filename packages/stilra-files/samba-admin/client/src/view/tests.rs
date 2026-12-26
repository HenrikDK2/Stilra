use super::*;
use crate::{
    devices::{Device, Reason},
    known::Known,
    network::Network,
    reach::Kind,
};

fn person(account: &str, owner: u32, uid: u32) -> Person {
    Person {
        account: account.into(),
        name: "Anna".into(),
        owner,
        uid,
        disabled: false,
        pending: None,
        permission: people::Permission::View,
    }
}

fn ban(key: &str, owner: Option<u32>) -> Entry {
    Entry {
        key: key.into(),
        reason: Reason::Owner,
        at: 1,
        owner,
    }
}

fn state() -> State {
    let mac = Device::parse("mac:02:00:00:00:00:01").unwrap();
    let node = Device::ZeroTier(0x89_e92c_eee5);
    let home = Trusted {
        network: Network::parse("ethernet:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:02:00:00:00:00:09")
            .unwrap(),
        name: "Home".into(),
        seen: Some((
            crate::fingerprint::Fingerprint {
                routers: vec![crate::fingerprint::Router {
                    ip: "192.168.1.1".parse().unwrap(),
                    mac: Some([2, 0, 0, 0, 0, 9]),
                }],
                ..Default::default()
            },
            crate::fingerprint::Anchor::None,
        )),
        pending: false,
        bound: None,
    };
    State {
        people: vec![
            person("anna-k7f3", 1000, 60706),
            person("bob-2222", 1001, 60707),
        ],
        pins: [
            ("anna-k7f3".into(), vec![mac]),
            ("bob-2222".into(), vec![node]),
        ]
        .into(),
        waiting: [("bob-2222".into(), vec![mac])].into(),
        bans: Bans {
            banned: vec![
                ban("zt:89e92ceee5", Some(1000)),
                ban("mac:02:00:00:00:00:02", Some(1001)),
                ban("ip:192.0.2.7", None),
            ],
            strikes: vec![],
        },
        trusted: [(1000, vec![home])].into(),
        known: [
            (
                mac,
                Known {
                    name: Some("ANNS-PC".into()),
                    seen: 9,
                    address: Some("192.168.1.7".parse().unwrap()),
                },
            ),
            (Device::Mac([2, 0, 0, 0, 0, 7]), Known::default()),
            (Device::Mac([2, 0, 0, 0, 0, 2]), Known::default()),
            (
                Device::parse("ip:192.0.2.7").unwrap(),
                Known {
                    name: None,
                    seen: 11,
                    address: Some("192.0.2.7".parse().unwrap()),
                },
            ),
        ]
        .into(),
        networks: Some(vec![Reachable {
            kind: Kind::Ethernet,
            network: None,
            name: "Home".into(),
            interface: "eth0".into(),
            addresses: vec!["192.168.0.146".parse().unwrap()],
            zerotier_private: None,
            shares: vec!["Photos".into(), "Bobs".into()],
        }]),
        shares: [("Photos".into(), 1000), ("Bobs".into(), 1001)].into(),
        runtime: Runtime::default(),
        attempts: vec![],
    }
}

#[test]
fn a_listed_share_is_off_until_samba_and_the_guard_run() {
    use crate::runtime::Fault;
    let mut state = state();
    let off = |state: &State, owner| {
        let view = View::of(owner, state);
        let decoded = View::decode(view.encode().unwrap().as_bytes()).unwrap();
        assert_eq!(decoded, view);
        view.runtime.off(view.shared)
    };
    assert_eq!(off(&state, 1000), Some(Fault::Units.reason()));
    assert_eq!(off(&state, 1002), None, "nothing shared, nothing off");
    state.runtime = Runtime {
        smbd: true,
        guard: true,
        fault: None,
    };
    assert_eq!(off(&state, 1000), None);
    state.runtime.fault = Some(Fault::Activate);
    assert_eq!(off(&state, 1001), Some(Fault::Activate.reason()));
    for fault in Fault::ALL {
        assert_eq!(Fault::parse(fault.code()), Some(fault));
    }
}

#[test]
fn an_owner_sees_only_their_people_devices_networks_and_bans() {
    let state = state();
    let anna = View::of(1000, &state);
    assert_eq!(anna.people.len(), 1);
    assert_eq!(anna.people[0].account, "anna-k7f3");
    assert_eq!(anna.pins.keys().collect::<Vec<_>>(), ["anna-k7f3"]);
    assert!(anna.waiting.is_empty());
    let keys: Vec<_> = anna.banned.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, ["zt:89e92ceee5", "ip:192.0.2.7"]);
    assert_eq!(anna.private.len(), 1);
    assert_eq!(anna.devices.len(), 2, "pinned and visible banned devices");
    assert_eq!(anna.networks.as_ref().unwrap()[0].shares, ["Photos"]);
    assert_eq!(anna.networks.as_ref().unwrap()[0].addresses.len(), 1);

    let bob = View::of(1001, &state);
    assert_eq!(bob.pins.keys().collect::<Vec<_>>(), ["bob-2222"]);
    assert_eq!(bob.waiting.keys().collect::<Vec<_>>(), ["bob-2222"]);
    assert!(bob.private.is_empty());
    assert_eq!(
        bob.devices.len(),
        3,
        "waiting and banned devices are known too"
    );
    assert_eq!(bob.networks.as_ref().unwrap()[0].shares, ["Bobs"]);
    assert!(!bob.banned.iter().any(|e| e.key == "zt:89e92ceee5"));

    let stranger = View::of(1002, &state);
    assert!(stranger.people.is_empty() && stranger.pins.is_empty());
    assert_eq!(stranger.banned.len(), 1);
    assert_eq!(
        stranger.devices.len(),
        1,
        "a ban without a pin is named too"
    );
}

#[test]
fn an_owner_sees_only_attempts_on_their_shares() {
    use crate::attempt::{Attempt, Reason};
    let mut state = state();
    let at = |owner, reason| Attempt {
        owner,
        share: "photos".into(),
        peer: "192.0.2.1".parse().unwrap(),
        at: 5,
        reason,
    };
    state.attempts = vec![at(1000, Reason::WrongPassword), at(1001, Reason::Banned)];
    let view = View::of(1000, &state);
    assert_eq!(view.attempts, [at(1000, Reason::WrongPassword)]);
    assert_eq!(View::decode(view.encode().unwrap().as_bytes()), Some(view));
}

#[test]
fn views_round_trip_and_reject_damage() {
    let mut state = state();
    state.people[0].pending = Some("/home/alex/Photos".into());
    state.people[0].permission = people::Permission::Edit;
    let view = View::of(1000, &state);
    assert_eq!(view.people[0].permission, people::Permission::Edit);
    let text = view.encode().unwrap();
    assert_eq!(View::decode(text.as_bytes()), Some(view));
    assert_eq!(
        View::decode(View::default().encode().unwrap().as_bytes()),
        Some(View::default())
    );
    assert!(View::decode(text.replace("anna-k7f3", "root").as_bytes()).is_none());
    assert!(View::decode(b"{}").is_none());
}

#[test]
fn an_oversized_owner_file_is_stale_and_never_read() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("view-limit-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let uid = fs::metadata(&dir).unwrap().uid();
    let write = |name: &str, len: Option<u64>| {
        let file = dir.join(name);
        fs::write(&file, "view").unwrap();
        if let Some(len) = len {
            fs::OpenOptions::new()
                .write(true)
                .open(&file)
                .unwrap()
                .set_len(len)
                .unwrap();
        }

        fs::set_permissions(&file, fs::Permissions::from_mode(0o400)).unwrap();
        file
    };
    assert!(current(&write("small", None), uid, "view"));
    assert!(!current(&write("changed", None), uid, "other"));
    // A sparse file one byte over the limit would otherwise be read whole.
    assert!(!current(&write("huge", Some(LIMIT + 1)), uid, "view"));
    assert!(!current(&write("sparse", Some(1 << 40)), uid, "view"));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn owners_for_includes_share_only_owners() {
    let mut state = state();
    state.people.clear();
    state.trusted.clear();
    state.bans.banned.clear();
    state.shares.clear();
    state.shares.insert("docs".into(), 2042);

    let owners = owners_for([], &state);
    assert!(owners.contains(&2042));
}
