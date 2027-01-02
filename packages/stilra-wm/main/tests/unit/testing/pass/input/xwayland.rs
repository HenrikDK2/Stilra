use super::*;
use wm::testing::internals::input::key_delivery::KeyDeliveryState as _;
use wm::testing::internals::xwayland::finish::XKeyFocusState as _;

fn pending(fixture: &mut Fixture) {
    let id = fixture.peer(0).probe.window;
    let surface = fixture
        .harness
        .state
        .surfaces
        .iter_mut()
        .find(|surface| surface.id == id)
        .unwrap();
    surface.x.window = Some(42);
    surface.mapped = true;
    fixture.harness.state.x.focus.change(Some(42));
}

#[stilra_unit::test]
fn acknowledged_handover_replays_a_complete_pair() {
    let mut fixture = Fixture::new();
    pending(&mut fixture);
    fixture.key(KEY, true);
    fixture.key(KEY, false);
    assert!(fixture.keys(0).is_empty());
    fixture.harness.state.finish_xfocus(42);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true), (KEY, false)]);
    fixture.harness.state.reset_input();
    fixture.pump();
    assert!(fixture.keys(0).is_empty());
}

#[stilra_unit::test]
fn abandoned_handover_and_reset_emit_no_orphan_release() {
    let mut fixture = Fixture::new();
    pending(&mut fixture);
    fixture.key(KEY, true);
    let other = fixture.add_peer();
    fixture.focus(other);
    fixture.harness.state.reset_input();
    fixture.pump();
    assert!(fixture.keys(0).is_empty());
    assert!(fixture.keys(other).is_empty());
}

#[stilra_unit::test]
fn reset_discards_input_that_is_still_waiting_for_x_focus() {
    let mut fixture = Fixture::new();
    pending(&mut fixture);
    fixture.key(KEY, true);
    fixture.harness.state.reset_input();
    fixture.harness.state.finish_xfocus(42);
    fixture.pump();
    assert!(fixture.keys(0).is_empty());
    fixture.key(KEY, true);
    fixture.key(KEY, false);
    assert_eq!(fixture.keys(0), [(KEY, true), (KEY, false)]);
}

#[stilra_unit::test]
fn discarded_queue_does_not_erase_a_previously_delivered_hold() {
    let mut fixture = Fixture::new();
    fixture.key(KEY, true);
    let (_ime, keyboard, _input) = fixture.ime();
    pending(&mut fixture);
    keyboard.key(2, KEY, 1);
    fixture.pump();
    fixture.harness.state.change_xfocus(None);
    fixture.harness.state.reset_input();
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true), (KEY, false)]);
}

#[stilra_unit::test]
fn overflowing_handover_does_not_record_an_unseen_press() {
    let mut fixture = Fixture::new();
    pending(&mut fixture);
    for _ in 0..129 {
        fixture.harness.state.key(1, KEY, true);
        fixture.harness.state.key(2, KEY, false);
    }
    fixture.harness.state.finish_xfocus(42);
    fixture.harness.state.reset_input();
    fixture.pump();
    assert!(fixture.keys(0).is_empty());
    fixture.key(KEY, true);
    fixture.key(KEY, false);
    assert_eq!(fixture.keys(0), [(KEY, true), (KEY, false)]);
}

#[stilra_unit::test]
fn discarded_queued_up_closes_a_previously_delivered_press() {
    let mut fixture = Fixture::new();
    fixture.key(KEY, true);
    fixture.key(31, true);
    pending(&mut fixture);
    fixture.key(KEY, false);
    assert_eq!(fixture.keys(0), [(KEY, true), (31, true)]);
    fixture.harness.state.change_xfocus(None);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, false)]);
    assert!(fixture.harness.state.seat.pressed[31]);
    fixture.key(31, false);
    assert_eq!(fixture.keys(0), [(31, false)]);
    fixture.harness.state.reset_input();
    fixture.pump();
    assert!(fixture.keys(0).is_empty());
}

#[stilra_unit::test]
fn overflow_acknowledgement_closes_delivered_keys_without_resetting_sources() {
    let mut fixture = Fixture::new();
    fixture.key(KEY, true);
    fixture.key(SHIFT, true);
    pending(&mut fixture);
    fixture.harness.state.key(1, KEY, false);
    for _ in 0..129 {
        fixture.harness.state.key(2, 30, true);
        fixture.harness.state.key(3, 30, false);
    }
    fixture.harness.state.finish_xfocus(42);
    fixture.pump();
    assert_eq!(
        fixture.keys(0),
        [(KEY, true), (SHIFT, true), (SHIFT, false), (KEY, false)]
    );
    assert!(fixture.harness.state.seat.pressed[SHIFT as usize]);
    assert_ne!(fixture.harness.state.seat.mods[0] & 1, 0);
    fixture.key(SHIFT, false);
    assert!(fixture.keys(0).is_empty());
}

#[stilra_unit::test]
fn reset_closes_delivered_holds_even_if_their_queued_up_overflowed() {
    let mut fixture = Fixture::new();
    fixture.key(KEY, true);
    pending(&mut fixture);
    fixture.harness.state.key(1, KEY, false);
    for _ in 0..129 {
        fixture.harness.state.key(2, 30, true);
        fixture.harness.state.key(3, 30, false);
    }
    fixture.harness.state.reset_input();
    fixture.harness.state.finish_xfocus(42);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true), (KEY, false)]);
}
