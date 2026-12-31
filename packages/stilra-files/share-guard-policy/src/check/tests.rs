#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::pairs::{Pair, Prefix};
use stilra_samba_admin_api::attempt::Reason as Why;
use stilra_samba_admin_api::devices::{Entry, Reason};

const NETWORK: u64 = 0x8056_c2e2_1c00_0001;

fn person(account: &str) -> Person {
    Person {
        account: account.into(),
        name: "Anna".into(),
        owner: 1000,
        uid: 60706,
        disabled: false,
        pending: None,
        permission: Default::default(),
    }
}

fn allowed() -> Allowed {
    let mut allowed = Allowed::default();
    let pair = |interface: &str, ip: &str, length| Pair {
        interface: interface.into(),
        prefix: Prefix::new(ip.parse().unwrap(), length).unwrap(),
    };
    allowed.shares.insert(
        "photos".into(),
        [
            pair("wlan0", "192.168.1.0", 24),
            pair("ztabc", "10.147.17.0", 24),
        ]
        .into(),
    );
    allowed
        .shares
        .insert("work".into(), [pair("ztabc", "10.147.17.0", 24)].into());
    allowed.zerotier.insert("ztabc".into(), NETWORK);
    allowed
}

fn lan(last: u8) -> Neighbour {
    Neighbour {
        interface: "wlan0".into(),
        mac: [2, 0, 0, 0, 0, last],
    }
}

#[test]
fn first_device_pins_and_others_are_refused_until_allowed() {
    let people = [person("anna-k7f3")];
    let members = ["anna-k7f3".to_string()];
    let allowed = allowed();
    let bans = Bans::default();
    let state = State {
        people: &people,
        members: &members,
        allowed: Some(&allowed),
        bans: &bans,
        folder_safe: true,
    };
    let request = Request {
        account: "Anna-K7F3",
        ip: "192.168.1.9".parse().unwrap(),
        share: "Photos",
    };
    let mut pins = Pins::new();
    let first = decide(&request, &state, Some(&lan(9)), &mut pins);
    assert_eq!(first.kind, CheckKind::Pinned);
    assert!(first.admitted());
    assert_eq!(pins["anna-k7f3"], [Device::Mac([2, 0, 0, 0, 0, 9])]);
    assert_eq!(
        decide(&request, &state, Some(&lan(9)), &mut pins).kind,
        CheckKind::Opened
    );
    let other = decide(&request, &state, Some(&lan(10)), &mut pins);
    assert_eq!(other.kind, CheckKind::NewDevice);
    assert!(!other.admitted());
    assert_eq!(pins["anna-k7f3"].len(), 1);
    // ZeroTier devices are pinned by node.
    let node = 0x89_e92c_eee5;
    let zt = Neighbour {
        interface: "ztabc".into(),
        mac: zerotier::mac(node, NETWORK),
    };
    let request = Request {
        ip: "10.147.17.5".parse().unwrap(),
        ..request
    };
    let decision = decide(&request, &state, Some(&zt), &mut pins);
    assert_eq!(decision.device, Some(Device::ZeroTier(node)));
    assert_eq!(decision.kind, CheckKind::NewDevice);
}

fn refusals(ip: std::net::IpAddr) -> Vec<(Request<'static>, Option<Neighbour>)> {
    vec![
        (
            Request {
                account: "anna-k7f3",
                ip,
                share: "work",
            },
            Some(lan(9)),
        ),
        (
            Request {
                account: "anna-k7f3",
                ip,
                share: "photos",
            },
            None,
        ),
        (
            Request {
                account: "anna-k7f3",
                ip: "192.168.2.9".parse().unwrap(),
                share: "photos",
            },
            Some(lan(9)),
        ),
        (
            Request {
                account: "anna-k7f3",
                ip,
                share: "photos",
            },
            Some(lan(0x66)),
        ),
        (
            Request {
                account: "ben-x2q9",
                ip,
                share: "photos",
            },
            Some(lan(9)),
        ),
        (
            Request {
                account: "carl-2222",
                ip,
                share: "photos",
            },
            Some(lan(9)),
        ),
        (
            Request {
                account: "anna-k7f3",
                ip,
                share: "photos",
            },
            Some(Neighbour {
                interface: "wlan0".into(),
                mac: [1, 0, 0, 0, 0, 1],
            }),
        ),
        (
            Request {
                account: "anna-k7f3",
                ip: "10.147.17.5".parse().unwrap(),
                share: "photos",
            },
            Some(Neighbour {
                interface: "ztabc".into(),
                mac: [6, 0, 0, 0, 0, 1],
            }),
        ),
    ]
}

#[test]
fn unknown_state_wrong_network_bans_and_strangers_are_refused_without_pinning() {
    let people = [
        person("anna-k7f3"),
        Person {
            disabled: true,
            ..person("ben-x2q9")
        },
    ];
    let members = ["anna-k7f3".to_string(), "ben-x2q9".to_string()];
    let allowed = allowed();
    let mut bans = Bans::default();
    bans.banned.push(Entry {
        key: "mac:02:00:00:00:00:66".into(),
        reason: Reason::Owner,
        at: 0,
        owner: Some(1000),
    });
    let state = State {
        people: &people,
        members: &members,
        allowed: Some(&allowed),
        bans: &bans,
        folder_safe: true,
    };
    let ip = "192.168.1.9".parse().unwrap();
    let mut pins = Pins::new();
    let cases = refusals(ip);
    for (index, (request, neighbour)) in cases.iter().enumerate() {
        let decision = decide(request, &state, neighbour.as_ref(), &mut pins);
        assert_eq!(decision.kind, CheckKind::Refused, "case {index}");
        let expected = [
            Why::WrongNetwork,
            Why::Neighbour,
            Why::WrongNetwork,
            Why::Banned,
            Why::AccountOff,
            Why::UnknownUser,
            Why::DeviceId,
        ];
        match expected.get(index) {
            Some(why) => assert_eq!(decision.reason, Some(*why), "case {index}"),
            None => assert!(decision.reason.is_some(), "case {index}"),
        }
    }
    assert!(pins.is_empty());
    let missing = State {
        allowed: None,
        ..state
    };
    let request = Request {
        account: "anna-k7f3",
        ip,
        share: "photos",
    };
    let unknown = decide(&request, &missing, Some(&lan(9)), &mut pins);
    assert_eq!(unknown.kind, CheckKind::Refused);
    assert_eq!(unknown.reason, Some(Why::State));
}

#[test]
fn a_replaced_folder_or_a_bridged_zerotier_network_is_refused() {
    let people = [person("anna-k7f3")];
    let members = ["anna-k7f3".to_string()];
    let mut allowed = allowed();
    let bans = Bans::default();
    let unsafe_folder = State {
        people: &people,
        members: &members,
        allowed: Some(&allowed),
        bans: &bans,
        folder_safe: false,
    };
    let request = Request {
        account: "anna-k7f3",
        ip: "192.168.1.9".parse().unwrap(),
        share: "photos",
    };
    let mut pins = Pins::new();
    let decision = decide(&request, &unsafe_folder, Some(&lan(9)), &mut pins);
    assert_eq!(decision.kind, CheckKind::Refused);
    assert_eq!(decision.reason, Some(Why::Folder));
    assert!(pins.is_empty());

    let member = Neighbour {
        interface: "ztabc".into(),
        mac: zerotier::mac(0x89_e92c_eee5, NETWORK),
    };
    assert_eq!(
        device(&member, &allowed),
        Some(Device::ZeroTier(0x89_e92c_eee5))
    );
    allowed.bridged.insert(NETWORK);
    assert_eq!(device(&member, &allowed), None);
}
