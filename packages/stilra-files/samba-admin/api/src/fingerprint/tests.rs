use super::*;

const MAC: [u8; 6] = [2, 0x11, 0x22, 0x33, 0x44, 0x55];

fn router(ip: &str, mac: Option<[u8; 6]>) -> Router {
    Router {
        ip: ip.parse().unwrap(),
        mac,
    }
}

fn home() -> Fingerprint {
    Fingerprint {
        routers: vec![
            router("192.168.1.1", Some(MAC)),
            router("fe80::1", Some(MAC)),
        ],
        dhcp: "192.168.1.1".parse().ok(),
        prefixes: vec![("192.168.1.0".parse().unwrap(), 24)],
        lldp: Some("02:11:22:33:44:55/3".into()),
    }
}

#[test]
fn every_recorded_signal_must_agree() {
    let recorded = home();
    assert_eq!(recorded.compare(&home(), true), Compared::Same);
    let changes: [fn(&mut Fingerprint); 5] = [
        |f| f.routers[0].mac = Some([2, 0, 0, 0, 0, 1]),
        |f| f.routers[0].ip = "192.168.1.254".parse().unwrap(),
        |f| f.dhcp = "192.168.1.2".parse().ok(),
        |f| f.prefixes[0].1 = 16,
        |f| f.lldp = Some("other/1".into()),
    ];
    for change in changes {
        let mut seen = home();
        change(&mut seen);
        assert_eq!(
            recorded.compare(&seen, true),
            Compared::Different,
            "{seen:?}"
        );
    }
    let mut other_router = home();
    other_router.routers[1].ip = "fe80::2".parse().unwrap();
    assert_eq!(recorded.compare(&other_router, true), Compared::Different);
}

#[test]
fn late_signals_wait_and_optional_ones_may_be_missing() {
    let recorded = home();
    let mut unresolved = home();
    unresolved.routers[0].mac = None;
    assert_eq!(recorded.compare(&unresolved, true), Compared::Absent);
    let mut leasing = home();
    leasing.dhcp = None;
    assert_eq!(recorded.compare(&leasing, false), Compared::Absent);
    assert_eq!(recorded.compare(&leasing, true), Compared::Different);
    // No IPv6 router, no LLDP yet: only the identifying family is required.
    let mut quiet = home();
    quiet.routers.truncate(1);
    quiet.lldp = None;
    assert_eq!(recorded.compare(&quiet, true), Compared::Same);
}

#[test]
fn ipv6_only_networks_are_identified_by_their_router() {
    let recorded = Fingerprint {
        routers: vec![router("fe80::1", Some(MAC))],
        prefixes: vec![("fd12:3456::".parse().unwrap(), 64)],
        ..Default::default()
    };
    assert_eq!(recorded.compare(&recorded.clone(), true), Compared::Same);
    let mut spoofed = recorded.clone();
    spoofed.prefixes[0].0 = "fd99::".parse().unwrap();
    assert_eq!(recorded.compare(&spoofed, true), Compared::Different);
    let mut provider = recorded.clone();
    provider.prefixes.clear();
    assert_eq!(recorded.compare(&provider, false), Compared::Absent);
    assert!(stable("fd00::".parse().unwrap()) && !stable("2001:db8::".parse().unwrap()));
}

#[expect(
    clippy::redundant_clone,
    reason = "perf-ok: security code left unchanged; clone kept as reviewed"
)]
#[test]
fn fingerprints_and_anchors_round_trip_and_reject_junk() {
    let value = home().to_value();
    assert_eq!(Fingerprint::from_value(&value), Some(home()));
    let mut extra = value.clone();
    if let Value::Dict(dict) = &mut extra {
        dict.insert("x", Value::Null);
    }
    assert_eq!(Fingerprint::from_value(&extra), None);
    assert_eq!(
        Fingerprint::from_value(&Fingerprint::default().to_value()),
        None
    );
    for text in [
        "none",
        "tls:MFkwEwYHKoZIzj0CAQ==",
        "ssh:ssh-ed25519:SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s",
    ] {
        let anchor = Anchor::parse(text).unwrap();
        assert_eq!(anchor.to_string(), text);
    }

    assert_eq!(
        Anchor::parse("none").unwrap().strength(),
        Strength::Recognized
    );
    assert_eq!(
        Anchor::parse("tls:AAAA").unwrap().strength(),
        Strength::Verified
    );
    for bad in [
        "",
        "tls:",
        "tls:***",
        "ssh:ssh-ed25519:MD5:aa",
        "ssh:a b:SHA256:x",
        "ssh:ssh-ed25519:SHA256:a\nb",
        "rsa:x",
    ] {
        assert_eq!(Anchor::parse(bad), None, "{bad:?}");
    }
}
