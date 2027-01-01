//! A blanked output composes its black frame once, then client damage under it is dropped.

use crate::output::hotplug::apply_output_states;
use crate::output::outputs::add_outputs;
use crate::session::idle::blank::IdleBlankState as _;
use crate::session::idle::evaluate::IdleEvaluateState as _;
use crate::session::idle::stages::IdleStagesState as _;
use crate::testing::PassHarness;
use wm_core::layout::Rect;

#[stilra_unit::test]
fn damage_under_a_presented_black_frame_is_dropped_until_unblank() {
    let (harness, _client) = PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let id = state.outputs[0].id;
    let canvas = state.outputs[0].canvas;
    state.dirty.clear();

    // Blanking damages the canvas: the black frame must still be composed.
    state.set_output_power(id, false);
    state.discard_blanked_damage();
    assert!(!state.dirty.is_empty(), "the black frame is pending");
    state.note_black_composing();
    state.black_frame_shown(state.clock.seq.wrapping_add(1));
    assert!(state.output_may_sleep(id));

    // The compose consumed it. Later client damage is dropped.
    state.dirty.clear();
    state.dirty.add(Rect::new(10, 10, 100, 100));
    state.discard_blanked_damage();
    assert!(state.dirty.is_empty(), "no compose or flip while blanked");

    state.set_output_power(id, false);
    assert!(state.output_may_sleep(id));
    state.dirty.add(canvas);
    state.discard_blanked_damage();
    assert!(
        state.dirty.is_empty(),
        "no full compose after duplicate Off"
    );

    state.set_output_power(id, false);
    state.dirty.add(Rect::new(10, 10, 100, 100));
    state.discard_blanked_damage();
    assert!(
        state.dirty.is_empty(),
        "repeat Off preserves the black presentation"
    );

    // Unblank repaints the whole output, and a second blank starts over.
    state.set_output_power(id, true);
    state.discard_blanked_damage();
    assert_eq!(state.dirty.iter().next().unwrap().clip(canvas), canvas);
    state.dirty.clear();
    state.set_output_power(id, false);
    state.dirty.clear();
    state.set_output_power(id, true);
    state.set_output_power(id, false);
    state.discard_blanked_damage();
    assert!(
        !state.dirty.is_empty(),
        "a re-blank shows black again first"
    );
}

#[stilra_unit::test]
fn an_output_plugged_back_during_screen_off_stays_dark_and_a_removed_one_is_forgotten() {
    let (harness, _client) = PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    add_outputs(&mut state, 1);
    let (first, second) = (state.outputs[0].id, state.outputs[1].id);
    let name = state.outputs[1].name.clone();
    state.session.idle.config.screen_off = Some(std::time::Duration::ZERO);
    state.idle_evaluate(stilra_sys::time::monotonic_ns());
    assert_eq!(state.session.idle.outputs_off, [first, second]);

    let mut named = wm_core::config::NamedOutput::new(&name);
    named.enabled = Some(false);
    assert!(apply_output_states(
        &mut state,
        std::slice::from_ref(&named)
    ));
    assert_eq!(
        state.session.idle.outputs_off,
        [first],
        "a removed output is forgotten"
    );

    named.enabled = Some(true);
    assert!(apply_output_states(&mut state, &[named]));
    assert!(
        state.session.idle.outputs_off.contains(&second),
        "it follows screen-off"
    );
}
