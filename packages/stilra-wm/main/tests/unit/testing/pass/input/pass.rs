use super::*;
use wm::testing::internals::config::ConfigState as _;

fn configure(fixture: &mut Fixture, target: usize) {
    let config = Config::parse("app target {\n global-keys = B\n}\n", Mods::SUPER).unwrap();
    assert_eq!(config.keys.pass[0].combo.key, KEY);
    let id = fixture.peer(target).probe.window;
    let state = &mut fixture.harness.state;
    let surface = state
        .surfaces
        .iter_mut()
        .find(|surface| surface.id == id)
        .unwrap();
    surface.mapped = true;
    surface.window.app_id = Some("target".into());
    surface.window.pass_combos.push(config.keys.pass[0].combo);
    state.seat.keys = config.keys;
    for keyboard in &mut state.seat.keyboards {
        keyboard.enable_routing();
    }
}

#[stilra_unit::test]
fn focused_pass_copy_and_remapped_forwarding_share_first_and_last_edges() {
    for pass_up_first in [false, true] {
        let mut fixture = Fixture::new();
        configure(&mut fixture, 0);
        let (_ime, keyboard, _input) = fixture.ime();
        fixture.key(KEY, true);
        fixture.key(30, true);
        keyboard.key(2, KEY, 1);
        fixture.pump();
        assert_eq!(fixture.keys(0), [(KEY, true)]);
        if pass_up_first {
            fixture.key(KEY, false);
        } else {
            keyboard.key(3, KEY, 0);
            fixture.pump();
        }
        assert!(fixture.keys(0).is_empty());
        if pass_up_first {
            keyboard.key(4, KEY, 0);
            fixture.pump();
        } else {
            fixture.key(KEY, false);
        }
        assert_eq!(fixture.keys(0), [(KEY, false)]);
        fixture.key(30, false);
    }
}

#[stilra_unit::test]
fn focused_pass_recipient_stays_focused_delivery_after_reload_and_leave() {
    let mut fixture = Fixture::new();
    configure(&mut fixture, 0);
    let (_ime, keyboard, _input) = fixture.ime();
    fixture.key(KEY, true);
    assert_eq!(fixture.keys(0), [(KEY, true)]);
    let path = std::env::current_exe().unwrap();
    let config = Config::parse(
        &format!(
            "app {} {{\n virtual-input = allow\n input-method = allow\n}}\n",
            path.display()
        ),
        Mods::SUPER,
    )
    .unwrap();
    fixture.harness.state.reload(config);
    fixture.pump();
    let other = fixture.add_peer();
    fixture.focus(other);
    let _input = fixture.text_input(other);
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
fn removing_a_focused_pass_recipient_keeps_its_forwarded_hold() {
    let mut fixture = Fixture::new();
    configure(&mut fixture, 0);
    let (_ime, keyboard, _input) = fixture.ime();
    fixture.key(KEY, true);
    keyboard.key(2, KEY, 1);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true)]);
    let id = fixture.peer(0).probe.window;
    let state = &mut fixture.harness.state;
    wm_input::keyboard::release_window(
        &mut state.seat.keyboards,
        id,
        &mut state.serial,
        state.seat.mods,
        state.focused.as_ref(),
        &mut state.trace,
    );
    fixture.pump();
    assert!(fixture.keys(0).is_empty());
    fixture.key(KEY, false);
    keyboard.key(3, KEY, 0);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, false)]);
}

#[stilra_unit::test]
fn explicit_background_pass_recipient_keeps_its_original_pair() {
    let mut fixture = Fixture::new();
    let other = fixture.add_peer();
    fixture.peer(other).probe.background_keys = true;
    configure(&mut fixture, other);
    fixture.key(KEY, true);
    fixture.key(KEY, false);
    assert_eq!(fixture.keys(other), [(KEY, true), (KEY, false)]);
    assert_eq!(fixture.keys(0), [(KEY, true), (KEY, false)]);
}
