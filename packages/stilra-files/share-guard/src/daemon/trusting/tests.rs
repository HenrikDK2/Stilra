#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

fn ask() -> Ask {
    Ask {
        interface: "eth0".into(),
        connection: "/c/1".into(),
        router: "192.168.1.1".parse().unwrap(),
        method: Method::Tls(vec![1]),
    }
}

#[test]
fn a_failed_proof_is_asked_again_a_bounded_number_of_times() {
    let mut trusting = Trusting::new().unwrap();
    let key = ask();
    for attempt in 1..=limits::PROBE_ATTEMPTS {
        trusting.proofs.insert(key.clone(), Some(None));
        trusting.failed(&key);
        trusting.again();
        let asked_again = !trusting.proofs.contains_key(&key);
        assert_eq!(asked_again, attempt < limits::PROBE_ATTEMPTS, "{attempt}");
    }
    assert!(trusting.gave_up(&key));
    // A trust change starts over.
    trusting.retry();
    assert!(trusting.failures.is_empty() && trusting.proofs.is_empty());
}

#[test]
fn a_pending_grant_goes_stale_off_its_connection_or_after_expiry() {
    use super::super::recording::stale;
    let network = Network::parse("wifi:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:486f6d65").unwrap();
    let entry = Trusted::on(network, "Home".into(), "/c/1".into(), 100);
    let live = |path: &str| vec![path.to_string()];
    assert!(!stale(&entry, &live("/c/1"), 101));
    // An evil twin is a new active connection with the same network key.
    assert!(stale(&entry, &live("/c/2"), 101));
    assert!(stale(&entry, &live("/c/1"), 100 + trust::PENDING_SECS));
    assert!(stale(&entry, &[], 101));
}

#[test]
fn one_routers_proof_does_not_postpone_another_ones_retry() {
    let mut trusting = Trusting::new().unwrap();
    let failing = ask();
    let answering = Ask {
        interface: "wlan0".into(),
        connection: "/c/2".into(),
        ..ask()
    };
    trusting.failed(&failing);
    trusting.proved(&answering);
    assert_eq!(trusting.pause.left(), Some(1));
    // Once every router answered, the next failure starts with a short pause again.
    trusting.proved(&failing);
    trusting.failed(&failing);
    assert_eq!((trusting.pause.secs(), trusting.pause.left()), (1, Some(1)));
}
