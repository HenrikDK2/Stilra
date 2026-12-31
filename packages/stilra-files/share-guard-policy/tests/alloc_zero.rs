//! Isolated process proving zero heap allocations on hot share-guard policy paths.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::IpAddr,
};
use stilra_samba_admin_api::{
    devices::{Bans, Device, Pins},
    fingerprint::{Anchor, Fingerprint, Router, Strength},
    people::Person,
    trust::Trusted,
};
use stilra_share_guard_policy::{
    anchor::{self, Verdict},
    audit::{self, CheckKind},
    check::{self, Neighbour, Request, State},
    firewall::{self, Backend},
    pairs::{Pair, Prefix, valid_interface},
    refusal::{self, Refusal},
    runtime::Allowed,
    zerotier,
};
use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn measure_allocs(work: impl FnOnce()) -> (u64, u64) {
    let before = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let after = allocation_totals();
    (after.0 - before.0, after.1 - before.1)
}

fn check_connection_hot_paths(ip: IpAddr, allowed: &Allowed) {
    let mac = [2, 0, 0, 0, 0, 9];
    let device = Device::Mac(mac);
    let neighbour = Neighbour {
        interface: "eth0".into(),
        mac,
    };
    let people = [Person {
        owner: 1000,
        uid: 60706,
        name: "Anna".into(),
        account: "anna-k7f3".into(),
        disabled: false,
        pending: None,
        permission: Default::default(),
    }];
    let members = vec!["anna-k7f3".to_owned()];
    let bans = Bans::default();
    let state = State {
        people: &people,
        members: &members,
        allowed: Some(allowed),
        bans: &bans,
        folder_safe: true,
    };
    let request = Request {
        account: "anna-k7f3",
        ip,
        share: "photos",
    };
    let mut pins: Pins = BTreeMap::new();
    pins.insert("anna-k7f3".into(), vec![device]);

    let (check_allocs, check_bytes) = measure_allocs(|| {
        for _ in 0..1_000 {
            let d = check::decide(&request, &state, Some(&neighbour), &mut pins);
            assert_eq!(d.kind, CheckKind::Opened);
            assert_eq!(check::device(&neighbour, allowed), Some(device));
        }
    });
    assert_eq!(
        (check_allocs, check_bytes),
        (0, 0),
        "check::decide(Opened) or check::device allocated"
    );

    let other_neighbour = Neighbour {
        interface: "eth0".into(),
        mac: [2, 0, 0, 0, 0, 10],
    };
    let bad_request = Request {
        account: "stranger",
        ip,
        share: "photos",
    };
    let (refuse_allocs, refuse_bytes) = measure_allocs(|| {
        for _ in 0..1_000 {
            let d1 = check::decide(&request, &state, Some(&other_neighbour), &mut pins);
            assert_eq!(d1.kind, CheckKind::NewDevice);
            let d2 = check::decide(&bad_request, &state, Some(&neighbour), &mut pins);
            assert_eq!(d2.kind, CheckKind::Refused);
        }
    });
    assert_eq!(
        (refuse_allocs, refuse_bytes),
        (0, 0),
        "check::decide(NewDevice/Refused) allocated"
    );
}

fn check_audit_and_prefix_paths(ip: IpAddr, prefix: Prefix, allowed: &Allowed) {
    let (audit_allocs, audit_bytes) = measure_allocs(|| {
        for _ in 0..1_000 {
            assert_eq!(audit::remote("ipv4:192.168.1.9:445"), Some(ip));
            assert_eq!(audit::remote("ipv6:::ffff:192.168.1.9:445"), Some(ip));
            assert!(audit::sign_in_reason("NT_STATUS_WRONG_PASSWORD", true, false).is_some());
        }
    });
    assert_eq!(
        (audit_allocs, audit_bytes),
        (0, 0),
        "audit::remote or sign_in_reason allocated"
    );

    let sub = Prefix::new("192.168.1.128".parse().unwrap(), 25).unwrap();
    let refused = Refusal {
        interface: "eth0".into(),
        ip,
    };
    let (pairs_allocs, pairs_bytes) = measure_allocs(|| {
        for _ in 0..1_000 {
            assert!(prefix.contains(ip));
            assert!(prefix.covers(&sub));
            assert!(valid_interface("eth0"));
            assert_eq!(refusal::reason(&refused, allowed), None);
        }
    });
    assert_eq!(
        (pairs_allocs, pairs_bytes),
        (0, 0),
        "pairs::Prefix or refusal::reason allocated"
    );
}

fn check_zerotier_anchor_and_firewall_paths() {
    let zt_conf = b"v=6\nt=0\nS=\\0\\0\\0\\0\\0\\0\\0\\0\nn=home\n";
    let (zt_allocs, zt_bytes) = measure_allocs(|| {
        for _ in 0..1_000 {
            assert_eq!(
                zerotier::config_network("8056c2e21c000001.conf"),
                Some(0x8056_c2e2_1c00_0001)
            );
            assert_eq!(zerotier::config_private(zt_conf), Some(true));
            assert!(!zerotier::config_bridged(zt_conf));
        }
    });
    assert_eq!(
        (zt_allocs, zt_bytes),
        (0, 0),
        "zerotier config parser allocated"
    );

    let fp = Fingerprint {
        routers: vec![Router {
            ip: "192.168.1.1".parse().unwrap(),
            mac: Some([2, 0, 0, 0, 0, 1]),
        }],
        ..Default::default()
    };
    let network = stilra_samba_admin_api::Network::parse(
        "ethernet:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:02:00:00:00:00:01",
    )
    .unwrap();
    let trusted = Trusted {
        network,
        name: "Home".into(),
        seen: Some((fp.clone(), Anchor::None)),
        pending: false,
        bound: None,
    };
    let (anchor_allocs, anchor_bytes) = measure_allocs(|| {
        for _ in 0..1_000 {
            assert!(anchor::recordable(&fp, true));
            assert_eq!(
                anchor::verdict(&trusted, &fp, true, None),
                Verdict::Open(Strength::Recognized)
            );
        }
    });
    assert_eq!(
        (anchor_allocs, anchor_bytes),
        (0, 0),
        "anchor::verdict or recordable allocated"
    );

    let mut buf = String::with_capacity(512);
    firewall::write_close_allows(Backend::Nftables, &mut buf);
    firewall::write_close_allows(Backend::Iptables, &mut buf);
    let (fw_allocs, fw_bytes) = measure_allocs(|| {
        for _ in 0..1_000 {
            firewall::write_close_allows(Backend::Nftables, &mut buf);
            firewall::write_close_allows(Backend::Iptables, &mut buf);
        }
    });
    assert_eq!(
        (fw_allocs, fw_bytes),
        (0, 0),
        "firewall::write_close_allows allocated"
    );
}

#[test]
fn hot_policy_paths_perform_zero_heap_allocations() {
    let ip: IpAddr = "192.168.1.9".parse().unwrap();
    let prefix = Prefix::new("192.168.1.0".parse().unwrap(), 24).unwrap();
    let mut allowed = Allowed::default();
    allowed.shares.insert(
        "photos".into(),
        BTreeSet::from([Pair {
            interface: "eth0".into(),
            prefix,
        }]),
    );

    check_connection_hot_paths(ip, &allowed);
    check_audit_and_prefix_paths(ip, prefix, &allowed);
    check_zerotier_anchor_and_firewall_paths();
}
