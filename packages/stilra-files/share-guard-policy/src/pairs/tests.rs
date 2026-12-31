#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

const HOME: &str = "wifi:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:486f6d65";
const CAFE: &str = "wifi:1b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:43616665";

fn prefix(text: &str) -> Prefix {
    let (ip, length) = text.split_once('/').unwrap();
    Prefix::new(ip.parse().unwrap(), length.parse().unwrap()).unwrap()
}

fn link(interface: &str, network: Option<&str>, prefixes: &[&str]) -> Link {
    Link {
        interface: interface.into(),
        network: network.map(|n| Network::parse(n).unwrap()),
        zerotier_private: false,
        prefixes: prefixes.iter().map(|p| prefix(p)).collect(),
    }
}

fn names(pairs: &BTreeSet<Pair>) -> Vec<String> {
    pairs
        .iter()
        .map(|p| format!("{}={}/{}", p.interface, p.prefix.address, p.prefix.length))
        .collect()
}

#[test]
fn prefixes_are_normalized_and_never_wider_than_one_link() {
    assert_eq!(prefix("192.168.1.77/24").address.to_string(), "192.168.1.0");
    assert_eq!(
        prefix("fd00:1:2:3::9/64").address.to_string(),
        "fd00:1:2:3::"
    );
    assert!(prefix("10.0.0.0/8").contains("10.200.0.1".parse().unwrap()));
    assert!(!prefix("192.168.1.0/24").contains("192.168.2.1".parse().unwrap()));
    assert!(!prefix("192.168.1.0/24").contains("::ffff:192.168.1.1".parse().unwrap()));
    for (ip, length) in [
        ("0.0.0.0", 0),
        ("10.0.0.0", 7),
        ("169.254.1.0", 16),
        ("127.0.0.1", 8),
        ("fe80::", 64),
        ("2001:db8::", 32),
    ] {
        assert_eq!(
            Prefix::new(ip.parse().unwrap(), length),
            None,
            "{ip}/{length}"
        );
    }
}

#[test]
fn availability_selects_links_per_share_and_unknown_state_exposes_nothing() {
    let mut zerotier = link(
        "ztabc",
        Some("zerotier:8056c2e21c000001"),
        &["10.147.17.0/24"],
    );
    zerotier.zerotier_private = true;
    let mut public_zt = link("ztdef", Some("zerotier:8056c2e21c000002"), &["10.9.0.0/16"]);
    public_zt.zerotier_private = false;
    let observed = Observed::Known(vec![
        link("wlan0", Some(HOME), &["192.168.1.0/24", "fd00:1::/64"]),
        link("eth0", None, &["10.0.0.0/24"]),
        zerotier,
        public_zt,
        link("docker0 bad", Some(CAFE), &["172.17.0.0/16"]),
    ]);
    let private = Availability::Private;
    let only = Availability::Only(Network::parse(HOME).unwrap());
    let all = Availability::All;
    let shares = [
        Share {
            name: "Photos",
            owner: 1000,
            available: &private,
        },
        Share {
            name: "Other",
            owner: 1001,
            available: &private,
        },
        Share {
            name: "Home",
            owner: 1001,
            available: &only,
        },
        Share {
            name: "Everywhere",
            owner: 1001,
            available: &all,
        },
    ];
    let mut trust = BTreeMap::new();
    trust.insert(1000, vec![Network::parse(HOME).unwrap()]);
    let result = allowed(&shares, &trust, &observed);
    assert_eq!(
        names(&result["photos"]),
        [
            "wlan0=192.168.1.0/24",
            "wlan0=fd00:1::/64",
            "ztabc=10.147.17.0/24"
        ]
    );
    // Trust is per owner.
    assert_eq!(names(&result["other"]), ["ztabc=10.147.17.0/24"]);
    assert_eq!(
        names(&result["home"]),
        ["wlan0=192.168.1.0/24", "wlan0=fd00:1::/64"]
    );
    // All networks still means identified interfaces and on-link prefixes only.
    assert_eq!(result["everywhere"].len(), 5);
    assert!(
        names(&result["everywhere"])
            .iter()
            .all(|n| !n.starts_with("docker0"))
    );
    assert_eq!(union(&result).len(), 5);
    assert!(allowed(&shares, &trust, &Observed::Unknown).is_empty());
}
