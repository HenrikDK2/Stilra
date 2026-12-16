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
