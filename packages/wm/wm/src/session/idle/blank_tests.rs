//! A blanked output composes its black frame once, then client damage under it is dropped.

use crate::testing::PassHarness;
use wm_core::layout::Rect;

#[test]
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

    // The compose consumed it. Later client damage is dropped.
    state.dirty.clear();
    state.dirty.add(Rect::new(10, 10, 100, 100));
    state.discard_blanked_damage();
    assert!(state.dirty.is_empty(), "no compose or flip while blanked");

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
