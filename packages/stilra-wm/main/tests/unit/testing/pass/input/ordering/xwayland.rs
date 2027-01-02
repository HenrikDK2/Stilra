use super::*;
use wm::testing::internals::input::key_delivery::KeyDeliveryState as _;
use wm::testing::internals::xwayland::finish::XKeyFocusState as _;

pub(super) fn pending(fixture: &mut Fixture) {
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
fn queued_modifier_results_wait_for_their_keys_and_replay_in_order() {
    let mut fixture = Fixture::new();
    pending(&mut fixture);
    events(&mut fixture, 0);
    fixture.key(SHIFT, true);
    fixture.key(KEY, true);
    fixture.key(KEY, false);
    fixture.key(SHIFT, false);
    assert!(events(&mut fixture, 0).is_empty());
    fixture.harness.state.finish_xfocus(42);
    fixture.pump();
    let wire = events(&mut fixture, 0);
    let mut mask = CLEAR;
    let mut keys = Vec::new();
    for event in wire {
        match event {
            Modifiers(value) => mask = value,
            Key(key, down) => keys.push((key, down, mask)),
            other => panic!("unexpected replay event: {other:?}"),
        }
    }
    assert_eq!(
        keys,
        [
            (SHIFT, true, CLEAR),
            (KEY, true, SHIFTED),
            (KEY, false, SHIFTED),
            (SHIFT, false, SHIFTED)
        ]
    );
    assert_eq!(mask, CLEAR);
}

#[stilra_unit::test]
fn standalone_override_remains_immediate_while_replay_restores_saved_context() {
    let mut fixture = Fixture::new();
    let keyboard = fixture.keyboard(0);
    pending(&mut fixture);
    events(&mut fixture, 0);
    fixture.key(KEY, true);
    keyboard.modifiers(1, 0, 0, 0);
    fixture.pump();
    assert_eq!(events(&mut fixture, 0), [Modifiers(SHIFTED)]);
    fixture.harness.state.finish_xfocus(42);
    fixture.pump();
    let mut mask = SHIFTED;
    let mut keys = Vec::new();
    for event in events(&mut fixture, 0) {
        match event {
            Modifiers(value) => mask = value,
            Key(key, down) => keys.push((key, down, mask)),
            other => panic!("unexpected replay event: {other:?}"),
        }
    }
    assert_eq!(keys, [(KEY, true, CLEAR)]);
    assert_eq!(mask, SHIFTED);
}

#[stilra_unit::test]
fn cancelling_an_unseen_modifier_key_restores_current_state_without_a_key() {
    let mut fixture = Fixture::new();
    pending(&mut fixture);
    events(&mut fixture, 0);
    fixture.key(SHIFT, true);
    assert!(events(&mut fixture, 0).is_empty());
    fixture.harness.state.change_xfocus(None);
    fixture.pump();
    assert_eq!(events(&mut fixture, 0), [Modifiers(SHIFTED)]);
    assert!(fixture.keys(0).is_empty());
}

#[stilra_unit::test]
fn coalesced_forwarding_owner_cannot_publish_a_still_queued_modifier_result() {
    let mut fixture = Fixture::new();
    pending(&mut fixture);
    events(&mut fixture, 0);
    fixture.key(SHIFT, true);
    let (ime, first, _input) = fixture.ime();
    let second = fixture.keyboard(ime);
    first.key(1, SHIFT, 1);
    fixture.pump();
    assert!(events(&mut fixture, 0).is_empty());
    second.key(2, SHIFT, 1);
    fixture.pump();
    assert!(events(&mut fixture, 0).is_empty());
    fixture.harness.state.finish_xfocus(42);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(SHIFT, true)]);
    events(&mut fixture, 0);
    fixture.key(SHIFT, false);
    first.key(3, SHIFT, 0);
    fixture.pump();
    assert!(events(&mut fixture, 0).is_empty());
    second.key(4, SHIFT, 0);
    fixture.pump();
    assert_eq!(
        events(&mut fixture, 0),
        [Key(SHIFT, false), Modifiers(CLEAR)]
    );
}
