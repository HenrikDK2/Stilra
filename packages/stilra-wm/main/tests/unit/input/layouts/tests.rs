use wm::testing::internals::input::keys::KeyEntryState as _;
use wm::testing::internals::input::layouts::LayoutState as _;
use wm_core::config::Config;
use wm_input::layouts::*;
use wm_state::State;

const SUPER: u32 = 125;
const SHIFT: u32 = 42;
const SPACE: u32 = 57;
const TWO: u32 = 3;

fn press(state: &mut State, keys: &[u32]) {
    for key in keys {
        state.key(1, *key, true);
    }
    for key in keys.iter().rev() {
        state.key(2, *key, false);
    }
}

/// A password can need the other layout; nothing else may run behind the lock.
#[stilra_unit::test]
fn a_locked_session_switches_its_layout_and_runs_no_other_shortcut() {
    let (harness, _client) = wm::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let mut config = Config::default();
    config.keyboard_layouts = ["us", "de"].map(Into::into).to_vec();
    config.keyboard_keymap = Some(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../libs/platform/keymap/src/us-de.xkb"
        )
        .into(),
    );
    let prepared = PreparedLayouts::load(&mut config, None).unwrap().unwrap();
    state.seat.keyboard_layouts = Some(Layouts::build(prepared, None).unwrap());
    let group = |state: &State| state.seat.keyboard_layouts.as_ref().unwrap().group();
    let (first, workspace) = (group(&state), state.model.active_workspace());
    state.session.lock.set_locked(true);

    for key in [SUPER, SHIFT, SPACE] {
        state.key(1, key, true);
    }

    let typed = state.seat.routes[SPACE as usize] != wm_input::KeyRoute::Binding;
    assert!(!typed, "the lock screen gets no space");
    for key in [SPACE, SHIFT, SUPER] {
        state.key(2, key, false);
    }
    let second = group(&state);
    assert_ne!(second, first);
    assert_eq!(
        state.seat.mods[3], second,
        "clients are told the new layout"
    );
    press(&mut state, &[SUPER, SHIFT, SPACE]);
    assert_eq!(group(&state), first);

    press(&mut state, &[SUPER, TWO]);
    assert_eq!(state.model.active_workspace(), workspace);
    state.next_keyboard_layout();
    assert_eq!(group(&state), first, "the panel's request stays refused");
}
