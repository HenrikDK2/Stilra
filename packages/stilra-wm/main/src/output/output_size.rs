//! Changing the output size or the output set while running, in
//! `wm_dispatch_base::output_cycle::size`.
#[cfg(feature = "unit-tests")]
use crate::output::effects::Effects;
#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use crate::window_management::arrange::ArrangeState as _;
#[cfg(feature = "unit-tests")]
use wm_dispatch_base::output_cycle::size;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_dispatch_base::output_cycle::size::frame_bytes;

/// The KMS output came back, possibly on another monitor.
#[cfg(feature = "unit-tests")]
pub(crate) fn display_replaced(state: &mut State, id: u32, size: (i32, i32), refresh_mhz: i32) {
    size::display_replaced::<Effects>(state, id, size, refresh_mhz);
}

#[cfg(feature = "unit-tests")]
pub(crate) fn sync_output_monitors(state: &mut State) {
    size::sync_output_monitors::<Effects>(state);
}

#[cfg(feature = "unit-tests")]
pub(super) fn outputs_changed(state: &mut State) {
    size::outputs_changed::<Effects>(state);
}

/// Another monitor can be connected while another console shows.
#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn a_replaced_display_keeps_its_windows_and_pointer_on_screen() {
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    display_replaced(&mut state, 1, (1920, 1080), 60_000);
    state.model.insert_with_geometry(7, None, None);
    state.model.insert_with_geometry(8, None, None);
    let corner = wm_core::layout::Rect::new(1500, 800, 400, 250);
    assert!(state.model.set_float(8, true, corner));
    state.arrange();
    state.pointer.hover.position = (1900.0, 1070.0);
    let before = state.model.rect(7).unwrap();
    assert!(before.w > 1280, "the window fills the first display");

    state.dirty.clear();
    display_replaced(&mut state, 1, (1280, 720), 144_000);
    let bounds = wm_core::layout::Rect::new(0, 0, 1280, 720);
    assert_eq!(state.bounds(), bounds);
    assert_eq!(state.outputs[0].native_size(), (1280, 720));
    assert_eq!(state.outputs[0].refresh_mhz, 144_000);
    for window in [7, 8] {
        let after = state.model.rect(window).unwrap();
        assert_eq!(after.clip(bounds), after, "window {window}");
    }
    assert_eq!(state.pointer.hover.position, (1279.0, 719.0));
    assert_eq!(state.dirty.iter().next(), Some(bounds));

    // The same display changes nothing.
    state.dirty.clear();
    display_replaced(&mut state, 1, (1280, 720), 144_000);
    assert!(state.dirty.is_empty());
}
