use super::*;
use wm_input_ops::input_devices::apply::DeviceApplyState as _;

#[stilra_unit::test]
fn physical_and_virtual_keys_release_only_their_own_hold() {
    for physical_first in [false, true] {
        for physical_up_first in [false, true] {
            let mut fixture = Fixture::new();
            let keyboard = fixture.keyboard(0);
            if physical_first {
                fixture.key(KEY, true);
            }
            keyboard.key(1, KEY, 1);
            fixture.pump();
            if !physical_first {
                fixture.key(KEY, true);
            }
            assert_eq!(fixture.keys(0), [(KEY, true)]);
            if physical_up_first {
                fixture.key(KEY, false);
            } else {
                keyboard.key(2, KEY, 0);
                fixture.pump();
            }
            assert!(fixture.keys(0).is_empty());
            assert!(fixture.harness.state.seat.pressed[KEY as usize]);
            if physical_up_first {
                keyboard.key(3, KEY, 0);
                fixture.pump();
            } else {
                fixture.key(KEY, false);
            }
            assert_eq!(fixture.keys(0), [(KEY, false)]);
        }
    }
}

#[stilra_unit::test]
fn two_virtual_keyboards_keep_overlapping_modifier_holds() {
    for first_up in 0..2 {
        let mut fixture = Fixture::new();
        let keyboards = [fixture.keyboard(0), fixture.keyboard(0)];
        for keyboard in &keyboards {
            keyboard.key(1, SHIFT, 1);
            fixture.pump();
        }
        assert_eq!(fixture.keys(0), [(SHIFT, true)]);
        keyboards[first_up].key(2, SHIFT, 0);
        fixture.pump();
        assert!(fixture.keys(0).is_empty());
        assert_ne!(fixture.harness.state.seat.mods[0] & 1, 0);
        keyboards[1 - first_up].key(3, SHIFT, 0);
        fixture.pump();
        assert_eq!(fixture.keys(0), [(SHIFT, false)]);
        assert_eq!(fixture.harness.state.seat.mods[0] & 1, 0);
    }
}

#[stilra_unit::test]
fn an_unmatched_backend_release_cannot_release_virtual_input() {
    let mut fixture = Fixture::new();
    let keyboard = fixture.keyboard(0);
    keyboard.key(1, SHIFT, 1);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(SHIFT, true)]);
    fixture.key(SHIFT, false);
    assert!(fixture.keys(0).is_empty());
    assert!(fixture.harness.state.seat.pressed[SHIFT as usize]);
    keyboard.key(2, SHIFT, 0);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(SHIFT, false)]);
}

#[stilra_unit::test]
fn physical_and_virtual_buttons_share_one_delivery_pair() {
    for physical_up_first in [false, true] {
        let mut fixture = Fixture::new();
        let pointer = fixture.pointer(0);
        fixture.button(LEFT, true);
        pointer.button(1, LEFT, wl_pointer::ButtonState::Pressed);
        fixture.pump();
        assert_eq!(fixture.buttons(0), [(LEFT, true)]);
        if physical_up_first {
            fixture.button(LEFT, false);
        } else {
            pointer.button(2, LEFT, wl_pointer::ButtonState::Released);
            fixture.pump();
        }
        assert!(fixture.buttons(0).is_empty());
        assert_eq!(fixture.harness.state.seat.pointer_focus.buttons_held, 1);
        if physical_up_first {
            pointer.button(3, LEFT, wl_pointer::ButtonState::Released);
            fixture.pump();
        } else {
            fixture.button(LEFT, false);
        }
        assert_eq!(fixture.buttons(0), [(LEFT, false)]);
        assert_eq!(fixture.harness.state.seat.pointer_focus.buttons_held, 0);
    }
}

#[stilra_unit::test]
fn routed_mice_coalesce_the_same_logical_button() {
    use stilra_input::{Raw, codes::EV_KEY};
    let mut fixture = Fixture::new();
    let one = fixture
        .harness
        .state
        .add_input_device("one", wm_input_ops::input_devices::Spec::Mouse);
    let two = fixture
        .harness
        .state
        .add_input_device("two", wm_input_ops::input_devices::Spec::Mouse);
    let raw = |down| Raw {
        kind: EV_KEY,
        code: LEFT as u16,
        value: i32::from(down),
        ..Raw::default()
    };
    fixture.harness.state.device_records(one, &[raw(true)]);
    fixture.harness.state.device_records(two, &[raw(true)]);
    fixture.pump();
    assert_eq!(fixture.buttons(0), [(LEFT, true)]);
    fixture.harness.state.device_records(one, &[raw(false)]);
    fixture.pump();
    assert!(fixture.buttons(0).is_empty());
    fixture.harness.state.device_records(two, &[raw(false)]);
    fixture.pump();
    assert_eq!(fixture.buttons(0), [(LEFT, false)]);
}

#[stilra_unit::test]
fn disconnecting_one_virtual_owner_keeps_the_other_hold() {
    let mut fixture = Fixture::new();
    let one = fixture.keyboard(0);
    let other = fixture.add_peer();
    let two = fixture.keyboard(other);
    for keyboard in [&one, &two] {
        keyboard.key(1, KEY, 1);
        fixture.pump();
    }
    assert_eq!(fixture.keys(0), [(KEY, true)]);
    fixture.clients[other] = None;
    fixture.pump();
    assert!(fixture.keys(0).is_empty());
    one.key(2, KEY, 0);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, false)]);
}

#[stilra_unit::test]
fn duplicated_and_invalid_source_edges_cannot_create_extra_deliveries() {
    let mut fixture = Fixture::new();
    let keyboard = fixture.keyboard(0);
    let pointer = fixture.pointer(0);
    for code in [KEY, 768, u32::MAX] {
        for state in [0, 1, 1, 0, 0] {
            keyboard.key(1, code, state);
        }
    }
    for code in [LEFT, 768, u32::MAX] {
        for state in [
            wl_pointer::ButtonState::Released,
            wl_pointer::ButtonState::Pressed,
            wl_pointer::ButtonState::Pressed,
            wl_pointer::ButtonState::Released,
            wl_pointer::ButtonState::Released,
        ] {
            pointer.button(1, code, state);
        }
    }
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true), (KEY, false)]);
    assert_eq!(fixture.buttons(0), [(LEFT, true), (LEFT, false)]);
}
