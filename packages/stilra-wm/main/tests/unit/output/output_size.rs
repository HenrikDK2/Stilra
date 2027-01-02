use wm::internals::output::output_size::display_replaced;
use wm_window_ops::arrange::ArrangeState as _;

/// Another monitor can be connected while another console shows.
#[stilra_unit::test]
fn a_replaced_display_keeps_its_windows_and_pointer_on_screen() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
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
