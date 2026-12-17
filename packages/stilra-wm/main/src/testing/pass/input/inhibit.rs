//! A client's shortcut inhibitor takes the compositor shortcuts, except the capture kill
//! switches and the lock: an app must not keep the user from stopping a capture.
use super::*;

const SUPER: u32 = 125;
const P: u32 = 25;
const TWO: u32 = 3;

fn chord(fixture: &mut Fixture, modifiers: &[u32], key: u32) {
    for &modifier in modifiers {
        fixture.key(modifier, true);
    }

    fixture.key(key, true);
    fixture.key(key, false);

    for &modifier in modifiers.iter().rev() {
        fixture.key(modifier, false);
    }
}

fn inhibited() -> Fixture {
    let mut fixture = Fixture::new();
    let peer = fixture.peer(0);
    let surface = peer.probe.surface.clone().unwrap();
    peer.bind_default::<InhibitManager>().inhibit_shortcuts(
        &surface,
        &peer.bind_default::<WlSeat>(),
        &peer.queue.handle(),
        (),
    );
    fixture.pump();
    assert!(
        fixture.harness.state.shortcuts_inhibited(),
        "the focused surface's inhibitor is active"
    );
    fixture
}

#[stilra_unit::test]
fn private_mode_still_toggles_under_an_inhibitor() {
    let mut fixture = inhibited();
    assert!(!fixture.harness.state.capture.private);
    chord(&mut fixture, &[SUPER, SHIFT], P);
    assert!(fixture.harness.state.capture.private);
    chord(&mut fixture, &[SUPER, SHIFT], P);
    assert!(!fixture.harness.state.capture.private);
}

#[stilra_unit::test]
fn other_shortcuts_stay_inhibited() {
    let mut fixture = inhibited();
    let before = fixture.harness.state.model.active_workspace();
    chord(&mut fixture, &[SUPER], TWO);
    assert_eq!(fixture.harness.state.model.active_workspace(), before);
    assert_eq!(fixture.keys(0).len(), 4, "the keys reached the client");
}

#[stilra_unit::test]
fn shortcuts_without_an_inhibitor_still_run() {
    let mut fixture = Fixture::new();
    chord(&mut fixture, &[SUPER], TWO);
    assert_ne!(fixture.harness.state.model.active_workspace(), 0);
}
