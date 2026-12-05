//! Name ownership on a private bus: claiming names and following their owners.

use stilra_dbus::testing::{ScriptedPeer, TestBus};
use stilra_dbus::{DO_NOT_QUEUE, NameWatch, OwnerChange, Ownership, own_name};

const NAMESPACE: &str = "org.example.Player";
const FIRST: &str = "org.example.Player.first";
const SECOND: &str = "org.example.Player.second";

/// Feeds messages to the watch until it reports a change.
fn next_change(peer: &mut ScriptedPeer, watch: &mut NameWatch) -> OwnerChange {
    loop {
        let message = peer.receive(|_| true);

        if let Some(change) = watch.handle(&mut peer.bus, &message).unwrap() {
            return change;
        }
    }
}

/// Feeds messages to the claim until the bus decides.
fn next_ownership(peer: &mut ScriptedPeer, claim: &mut stilra_dbus::OwnedName) -> Ownership {
    loop {
        let message = peer.receive(|_| true);

        if let Some(ownership) = claim.handle(&message) {
            return ownership;
        }
    }
}

#[test]
fn names_are_claimed_and_followed() {
    let Some(bus) = TestBus::start() else { return };

    // The first player is on the bus before anyone watches.
    let mut first = bus.peer();
    let mut first_claim = own_name(&mut first.bus, FIRST, DO_NOT_QUEUE).unwrap();

    assert_eq!(
        next_ownership(&mut first, &mut first_claim),
        Ownership::Acquired
    );
    assert!(first_claim.owned());

    let mut rival = bus.peer();
    let mut rival_claim = own_name(&mut rival.bus, FIRST, DO_NOT_QUEUE).unwrap();

    assert_eq!(
        next_ownership(&mut rival, &mut rival_claim),
        Ownership::Denied
    );
    assert!(!rival_claim.owned());

    // The watch finds the existing player through the name list.
    let mut observer = bus.peer();
    let mut watch = NameWatch::namespace(&mut observer.bus, NAMESPACE).unwrap();
    let found = next_change(&mut observer, &mut watch);

    assert_eq!(found.name, FIRST);
    assert_eq!(found.previous, None);
    assert!(found.owner.is_some());
    assert_eq!(watch.owner(FIRST), found.owner.as_deref());

    // A second player appears, then the first leaves the bus.
    let mut second = bus.peer();
    let _second_claim = own_name(&mut second.bus, SECOND, 0).unwrap();
    let appeared = next_change(&mut observer, &mut watch);

    assert_eq!(appeared.name, SECOND);

    drop(first);
    drop(rival);

    let left = next_change(&mut observer, &mut watch);

    assert_eq!(left.name, FIRST);
    assert_eq!(left.previous, found.owner);
    assert_eq!(left.owner, None);
    assert_eq!(watch.owner(FIRST), None);
}
