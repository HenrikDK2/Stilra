#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

#[test]
fn per_sender_cap_rejects_overflow_and_disconnect_releases_slots() {
    let mut cookies = Cookies::default();
    let mut held = Vec::new();
    for _ in 0..MAX_INHIBITS_PER_SENDER {
        held.push(
            cookies
                .acquire(":1.10")
                .ok()
                .expect("within per-sender cap"),
        );
    }
    assert_eq!(
        cookies.acquire(":1.10").unwrap_err().name,
        "org.freedesktop.DBus.Error.LimitsExceeded"
    );
    assert_eq!(cookies.owners.len(), MAX_INHIBITS_PER_SENDER);

    // Wrong owner cannot release another peer's cookie.
    assert!(cookies.release(held[0], Some(":1.99")).is_err());
    assert!(cookies.release(held[0], None).is_err());

    // Valid release frees one slot for the same sender.
    assert!(cookies.release(held[0], Some(":1.10")).is_ok());
    assert!(cookies.acquire(":1.10").is_ok());

    // Sender disconnect removes all its cookies and per-sender count.
    cookies.remove_owner(":1.10");
    assert!(cookies.owners.is_empty());
    assert!(!cookies.per_sender.contains_key(":1.10"));
    assert!(cookies.acquire(":1.10").is_ok());
}

#[test]
fn global_cap_rejects_overflow_across_senders() {
    let mut cookies = Cookies::default();
    let senders = MAX_INHIBITS_GLOBAL / MAX_INHIBITS_PER_SENDER;
    for s in 0..senders {
        let name = format!(":1.{s}");
        for _ in 0..MAX_INHIBITS_PER_SENDER {
            assert!(cookies.acquire(&name).is_ok());
        }
    }
    assert_eq!(cookies.owners.len(), MAX_INHIBITS_GLOBAL);
    assert_eq!(
        cookies.acquire(":1.extra").unwrap_err().name,
        "org.freedesktop.DBus.Error.LimitsExceeded"
    );
}

#[test]
fn match_state_subscribes_only_while_cookies_active_and_clears_vanished_owner() {
    let mut state = MatchState::default();
    let mut cookies = Cookies::default();

    // Idle start: not subscribed, no unsubscribe needed.
    assert!(state.needs_subscribe());
    assert!(state.needs_owner_check());
    assert!(!state.take_unsubscribe(false));

    // First inhibit subscribes (AddMatch serial=10) before storing cookie and tracks NameHasOwner.
    state.mark_subscribing(10);
    assert!(!state.needs_subscribe());
    assert!(state.needs_owner_check());
    state.record_owner_check(42, ":1.55");
    let _c0 = cookies.acquire(":1.55").ok().unwrap();

    // Second peer inhibits while AddMatch (serial=10) is STILL in flight:
    // needs_owner_check() must remain true so the second peer is also verified.
    assert!(state.needs_owner_check());
    state.record_owner_check(43, ":1.56");
    let _c_second = cookies.acquire(":1.56").ok().unwrap();

    // Both peers vanished before AddMatch took effect: NameHasOwner=false clears both.
    state.handle_owner_reply(42, false, &mut cookies);
    state.handle_owner_reply(43, false, &mut cookies);
    assert!(cookies.owners.is_empty());
    assert!(state.take_unsubscribe(!cookies.owners.is_empty()));
    assert!(state.needs_subscribe());

    // Normal acquire + AddMatch confirmation stops further NameHasOwner checks;
    // release of last cookie unsubscribes.
    state.mark_subscribing(20);
    assert!(state.needs_owner_check());
    state.handle_add_match_reply(20);
    assert!(!state.needs_owner_check());

    let c1 = cookies.acquire(":1.60").ok().unwrap();
    let c2 = cookies.acquire(":1.60").ok().unwrap();
    assert!(cookies.release(c1, Some(":1.60")).is_ok());
    assert!(!state.take_unsubscribe(!cookies.owners.is_empty()));
    assert!(cookies.release(c2, Some(":1.60")).is_ok());
    assert!(state.take_unsubscribe(!cookies.owners.is_empty()));
    assert!(state.needs_subscribe());
    assert!(state.needs_owner_check());
}
