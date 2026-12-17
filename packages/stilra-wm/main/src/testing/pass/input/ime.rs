use super::*;

#[stilra_unit::test]
fn ime_forwards_the_same_code_without_blocking_its_upstream_release() {
    let mut fixture = Fixture::new();
    let (ime, keyboard, _input) = fixture.ime();
    fixture.peer(ime).probe.forward = Some(keyboard);
    fixture.key(KEY, true);
    assert_eq!(fixture.peer(ime).probe.grabbed, [(KEY, true)]);
    assert!(fixture.keys(0).is_empty());
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true)]);
    fixture.key(KEY, false);
    assert_eq!(fixture.peer(ime).probe.grabbed, [(KEY, true), (KEY, false)]);
    assert!(fixture.harness.state.seat.pressed[KEY as usize]);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, false)]);
    assert!(!fixture.harness.state.seat.pressed[KEY as usize]);
}

#[stilra_unit::test]
fn forwarded_release_before_hardware_release_preserves_the_hardware_hold() {
    let mut fixture = Fixture::new();
    let (ime, keyboard, _input) = fixture.ime();
    fixture.key(SHIFT, true);
    keyboard.key(2, SHIFT, 1);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(SHIFT, true)]);
    keyboard.key(3, SHIFT, 0);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(SHIFT, false)]);
    assert!(fixture.harness.state.seat.pressed[SHIFT as usize]);
    assert_ne!(fixture.harness.state.seat.mods[0] & 1, 0);
    fixture.key(SHIFT, false);
    assert_eq!(
        fixture.peer(ime).probe.grabbed,
        [(SHIFT, true), (SHIFT, false)]
    );
    assert!(fixture.keys(0).is_empty());
}

#[stilra_unit::test]
fn forwarding_lane_survives_text_input_deactivation() {
    let mut fixture = Fixture::new();
    let (ime, keyboard, input) = fixture.ime();
    fixture.key(KEY, true);
    keyboard.key(2, KEY, 1);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true)]);
    input.disable();
    input.commit();
    fixture.pump();
    fixture.key(KEY, false);
    assert_eq!(fixture.peer(ime).probe.grabbed, [(KEY, true), (KEY, false)]);
    keyboard.key(3, KEY, 0);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, false)]);
}

#[stilra_unit::test]
fn preexisting_app_hold_and_forwarded_hold_survive_focus_change_independently() {
    let mut fixture = Fixture::new();
    fixture.key(KEY, true);
    assert_eq!(fixture.keys(0), [(KEY, true)]);
    let (_ime, keyboard, _input) = fixture.ime();
    let other = fixture.add_peer();
    fixture.focus(other);
    let _other_input = fixture.text_input(other);
    // Leave resets app zero's logical keys. The new forwarded press belongs
    // only to the new active surface; the old upstream hold still exists.
    keyboard.key(2, KEY, 1);
    fixture.pump();
    assert_eq!(fixture.keys(other), [(KEY, true)]);
    fixture.key(KEY, false);
    assert!(fixture.keys(0).is_empty());
    assert!(fixture.keys(other).is_empty());
    keyboard.key(3, KEY, 0);
    fixture.pump();
    assert_eq!(fixture.keys(other), [(KEY, false)]);
}

#[stilra_unit::test]
fn same_client_surface_change_allows_a_fresh_forwarded_press() {
    let mut fixture = Fixture::new();
    fixture.key(KEY, true);
    assert_eq!(fixture.keys(0), [(KEY, true)]);
    let (_ime, keyboard, input) = fixture.ime();
    let second = fixture.add_surface(0);
    fixture.harness.state.change_focus(Some(second));
    fixture.pump();
    input.enable();
    input.commit();
    fixture.pump();
    keyboard.key(2, KEY, 1);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true)]);
    fixture.key(KEY, false);
    assert!(fixture.keys(0).is_empty());
    keyboard.key(3, KEY, 0);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, false)]);
}

#[stilra_unit::test]
fn forwarding_resources_coown_remapped_keys() {
    let mut fixture = Fixture::new();
    let (ime, first, _input) = fixture.ime();
    let second = fixture.keyboard(ime);
    fixture.key(KEY, true);
    for keyboard in [&first, &second] {
        keyboard.key(2, 30, 1);
        fixture.pump();
    }
    assert_eq!(fixture.keys(0), [(30, true)]);
    fixture.key(KEY, false);
    assert_eq!(fixture.peer(ime).probe.grabbed, [(KEY, true), (KEY, false)]);
    first.key(3, 30, 0);
    fixture.pump();
    assert!(fixture.keys(0).is_empty());
    second.key(4, 30, 0);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(30, false)]);
}

#[stilra_unit::test]
fn revocation_and_reset_retire_forwarded_delivery_once() {
    for reset in [false, true] {
        let mut fixture = Fixture::new();
        let (_ime, keyboard, _input) = fixture.ime();
        fixture.key(KEY, true);
        keyboard.key(2, KEY, 1);
        fixture.pump();
        assert_eq!(fixture.keys(0), [(KEY, true)]);
        if reset {
            fixture.harness.state.reset_input();
        } else {
            fixture.permissions(false);
        }
        fixture.pump();
        assert_eq!(fixture.keys(0), [(KEY, false)]);
        fixture.key(KEY, false);
        keyboard.key(3, KEY, 0);
        fixture.pump();
        assert!(fixture.keys(0).is_empty());
    }
}

#[stilra_unit::test]
fn preexisting_and_forwarded_holds_in_one_client_share_one_pair() {
    for first_up in [false, true] {
        let mut fixture = Fixture::new();
        fixture.key(KEY, true);
        let (_ime, keyboard, _input) = fixture.ime();
        keyboard.key(2, KEY, 1);
        fixture.pump();
        assert_eq!(fixture.keys(0), [(KEY, true)]);
        if first_up {
            fixture.key(KEY, false);
        } else {
            keyboard.key(3, KEY, 0);
            fixture.pump();
        }
        assert!(fixture.keys(0).is_empty());
        if first_up {
            keyboard.key(4, KEY, 0);
            fixture.pump();
        } else {
            fixture.key(KEY, false);
        }
        assert_eq!(fixture.keys(0), [(KEY, false)]);
    }
}
