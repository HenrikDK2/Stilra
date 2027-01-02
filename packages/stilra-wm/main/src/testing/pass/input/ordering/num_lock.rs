use super::*;
use crate::input::focus::FocusState as _;
use crate::xwayland::finish::XKeyFocusState as _;

const NUM_LOCK: [u32; 4] = [0, 0, 16, 0];

fn backend(fixture: &mut Fixture, down: bool, led: Option<bool>) {
    let state = &mut fixture.harness.state;
    let id = state.trace.next_input_id();
    // Same ingress used after KMS obtains the LED result; no physical device.
    state.key_from_device((1, 69, down), id, None, led);
    fixture.pump();
}

#[stilra_unit::test]
fn backend_num_lock_result_follows_the_key_that_changed_it() {
    let mut fixture = Fixture::new();
    events(&mut fixture, 0);
    backend(&mut fixture, true, Some(true));
    backend(&mut fixture, false, None);
    backend(&mut fixture, true, Some(false));
    backend(&mut fixture, false, None);
    assert_eq!(
        events(&mut fixture, 0),
        [
            Key(69, true),
            Modifiers(NUM_LOCK),
            Key(69, false),
            Key(69, true),
            Modifiers(CLEAR),
            Key(69, false),
        ]
    );
}

#[stilra_unit::test]
fn queued_num_lock_preserves_its_pre_key_context() {
    let mut fixture = Fixture::new();
    xwayland::pending(&mut fixture);
    events(&mut fixture, 0);
    backend(&mut fixture, true, Some(true));
    assert!(events(&mut fixture, 0).is_empty());
    fixture.harness.state.finish_xfocus(42);
    fixture.pump();
    let mut mask = CLEAR;
    let mut keys = Vec::new();
    for event in events(&mut fixture, 0) {
        match event {
            Modifiers(value) => mask = value,
            Key(key, down) => keys.push((key, down, mask)),
            other => panic!("unexpected replay event: {other:?}"),
        }
    }
    assert_eq!(keys, [(69, true, CLEAR)]);
    assert_eq!(mask, NUM_LOCK);
}

#[stilra_unit::test]
fn coalesced_led_result_publishes_without_a_key_but_rejected_input_does_not() {
    let mut fixture = Fixture::new();
    let keyboard = fixture.keyboard(0);
    keyboard.key(1, 69, 1);
    fixture.pump();
    xwayland::pending(&mut fixture);
    events(&mut fixture, 0);
    backend(&mut fixture, true, Some(true));
    assert_eq!(events(&mut fixture, 0), [Modifiers(NUM_LOCK)]);
    backend(&mut fixture, true, Some(false));
    let state = &mut fixture.harness.state;
    let id = state.trace.next_input_id();
    state.key_from_device((1, 768, true), id, None, Some(false));
    fixture.pump();
    assert!(events(&mut fixture, 0).is_empty());
    assert_eq!(
        fixture.harness.state.consent.share.shortcuts.num_lock_led,
        Some(true)
    );
    assert_eq!(fixture.harness.state.seat.mods, NUM_LOCK);
}

#[stilra_unit::test]
fn standalone_num_lock_notification_is_immediate_during_a_focus_ticket() {
    let mut fixture = Fixture::new();
    xwayland::pending(&mut fixture);
    events(&mut fixture, 0);
    fixture.harness.state.set_num_lock(true);
    fixture.pump();
    assert_eq!(events(&mut fixture, 0), [Modifiers(NUM_LOCK)]);
}
