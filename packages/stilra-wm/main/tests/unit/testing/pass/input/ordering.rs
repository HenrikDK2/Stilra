//! Modifier snapshots around actual key delivery, over the private wire fixture.
use super::*;
use Wire::{Enter, Key, Leave, Modifiers};

pub(crate) mod ime;
pub(crate) mod num_lock;
pub(crate) mod pass;
pub(crate) mod xwayland;

const CLEAR: [u32; 4] = [0; 4];
const SHIFTED: [u32; 4] = [1, 0, 0, 0];

fn events(fixture: &mut Fixture, client: usize) -> Vec<Wire> {
    std::mem::take(&mut fixture.peer(client).probe.events)
}

fn grabbed(fixture: &mut Fixture, client: usize) -> Vec<Wire> {
    std::mem::take(&mut fixture.peer(client).probe.grab_events)
}

#[stilra_unit::test]
fn direct_modifier_edges_precede_their_resulting_masks() {
    let mut fixture = Fixture::new();
    events(&mut fixture, 0);
    fixture.key(SHIFT, true);
    fixture.key(SHIFT, false);
    assert_eq!(
        events(&mut fixture, 0),
        [
            Key(SHIFT, true),
            Modifiers(SHIFTED),
            Key(SHIFT, false),
            Modifiers(CLEAR)
        ]
    );
}

#[stilra_unit::test]
fn caps_lock_press_precedes_its_toggle_and_release_does_not_toggle() {
    let mut fixture = Fixture::new();
    events(&mut fixture, 0);
    fixture.key(58, true);
    fixture.key(58, false);
    assert_eq!(
        events(&mut fixture, 0),
        [Key(58, true), Modifiers([0, 0, 2, 0]), Key(58, false)]
    );
}

#[stilra_unit::test]
fn ordinary_virtual_and_physical_modifiers_coalesce_in_wire_order() {
    for physical_up_first in [false, true] {
        let mut fixture = Fixture::new();
        let keyboard = fixture.keyboard(0);
        events(&mut fixture, 0);
        keyboard.key(1, SHIFT, 1);
        fixture.pump();
        fixture.key(SHIFT, true);
        assert_eq!(
            events(&mut fixture, 0),
            [Key(SHIFT, true), Modifiers(SHIFTED)]
        );
        if physical_up_first {
            fixture.key(SHIFT, false);
        } else {
            keyboard.key(2, SHIFT, 0);
            fixture.pump();
        }
        assert!(events(&mut fixture, 0).is_empty());
        if physical_up_first {
            keyboard.key(3, SHIFT, 0);
            fixture.pump();
        } else {
            fixture.key(SHIFT, false);
        }
        assert_eq!(
            events(&mut fixture, 0),
            [Key(SHIFT, false), Modifiers(CLEAR)]
        );
    }
}

#[stilra_unit::test]
fn standalone_virtual_modifiers_publish_without_waiting_for_a_key() {
    let mut fixture = Fixture::new();
    let keyboard = fixture.keyboard(0);
    events(&mut fixture, 0);
    keyboard.modifiers(1, 0, 2, 0);
    fixture.pump();
    assert_eq!(events(&mut fixture, 0), [Modifiers([1, 0, 2, 0])]);
    assert!(fixture.keys(0).is_empty());
}

#[stilra_unit::test]
fn focus_enter_keeps_its_immediate_modifier_synchronization() {
    let mut fixture = Fixture::new();
    let other = fixture.add_peer();
    fixture.key(SHIFT, true);
    events(&mut fixture, 0);
    events(&mut fixture, other);
    fixture.focus(other);
    assert_eq!(events(&mut fixture, 0), [Leave]);
    assert_eq!(events(&mut fixture, other), [Enter, Modifiers(SHIFTED)]);
    fixture.key(SHIFT, false);
    assert_eq!(events(&mut fixture, other), [Modifiers(CLEAR)]);
}

#[stilra_unit::test]
fn consumed_modifier_binding_still_uses_post_state_and_publishes_it() {
    for pending in [false, true] {
        let mut fixture = Fixture::new();
        let config =
            Config::parse("keybinds {\n Shift+Left-Shift = exit\n}\n", Mods::SUPER).unwrap();
        fixture.harness.state.seat.keys = config.keys;
        if pending {
            xwayland::pending(&mut fixture);
        }
        events(&mut fixture, 0);
        fixture.key(SHIFT, true);
        assert!(fixture.harness.state.session.exit);
        assert!(matches!(
            fixture.harness.state.seat.routes[SHIFT as usize],
            wm_input::KeyRoute::Binding
        ));
        assert_eq!(events(&mut fixture, 0), [Modifiers(SHIFTED)]);
        fixture.key(SHIFT, false);
        assert_eq!(events(&mut fixture, 0), [Modifiers(CLEAR)]);
    }
}
