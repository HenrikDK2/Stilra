//! GPU capture freshness predicate and capture epoch invalidation tests.
use stilra_journey::testing::scene::Scene;
use wm_capture::content::Content;
use wm_capture_ops::jobs::CaptureJobsDone as _;
use wm_capture_ops::lifecycle::CaptureLifecycle as _;
use wm_color_ops::output_color::{
    Settings, {self},
};
use wm_core::pixels::Pixels;
use wm_render::views::ViewsState as _;
use wm_render::views::frame::monitor_composed;
use wm_scene::underlay::UnderlayState as _;
use wm_window::outputs::add_outputs;

#[stilra_unit::test]
fn monitor_composed_allows_fresh_gpu_capture_while_next_frame_is_dirty() {
    // Fresh GPU capture delivers immediately even when next-frame damage is queued.
    assert!(monitor_composed(false, true, true, true));
    assert!(monitor_composed(false, false, true, true));
    assert!(monitor_composed(false, false, true, false));

    // Pending damage still blocks when GPU capture is not fresh for the current epoch.
    assert!(!monitor_composed(false, true, true, false));

    // Direct scanout or an in-flight GPU capture always blocks delivery.
    for dirty in [false, true] {
        for fresh in [false, true] {
            assert!(!monitor_composed(true, dirty, true, fresh));
            assert!(!monitor_composed(false, dirty, false, fresh));
        }
    }
}

#[stilra_unit::test]
fn capture_epoch_invalidates_at_lifecycle_exclusion_lock_layout_and_color_boundaries() {
    let mut scene = Scene::new(0);
    let state = &mut scene.state;
    let mut expected = state.capture.epoch;

    // Cursor capture does not read State.frame, so it leaves the epoch intact.
    let cursor_id = state.capture.allocate_id();
    state.start_capture(cursor_id, None, Content::Cursor, None);
    assert_eq!(state.capture.epoch, expected);

    // Output capture bumps the epoch so pre-capture pixels are never delivered.
    let output_id = state.capture.allocate_id();
    state.start_capture(output_id, None, Content::Output { cursor: false }, None);
    expected = expected.wrapping_add(1);
    assert_eq!(state.capture.epoch, expected);

    // Stable exclusion layout leaves the epoch unchanged; a layout change bumps it.
    state.prepare_capture();
    assert_eq!(state.capture.epoch, expected);

    state.overlays.banner = Some(wm_view_model::overlay::Banner::message(
        state.w,
        state.h,
        "notice",
        &state.style.theme,
    ));
    state.prepare_capture();
    expected = expected.wrapping_add(1);
    assert_eq!(state.capture.epoch, expected);

    // Repeating prepare_capture with the same banner layout does not bump again.
    state.prepare_capture();
    assert_eq!(state.capture.epoch, expected);

    // Lock and canvas changes invalidate the epoch.
    state.capture_lock_changed();
    expected = expected.wrapping_add(1);
    assert_eq!(state.capture.epoch, expected);

    state.capture_canvas_changed();
    expected = expected.wrapping_add(1);
    assert_eq!(state.capture.epoch, expected);

    // Output layout view placement and joining invalidate the epoch.
    add_outputs(state, 1);
    let ids: Vec<u32> = state.outputs.iter().map(|output| output.id).collect();
    state.split_views(&ids);
    expected = expected.wrapping_add(1);
    assert_eq!(state.capture.epoch, expected);

    state.place_views();
    expected = expected.wrapping_add(1);
    assert_eq!(state.capture.epoch, expected);

    state.drop_view(ids[1]);
    expected = expected.wrapping_add(1);
    assert_eq!(state.capture.epoch, expected);

    // HDR output color start and stop invalidate the epoch.
    let settings = Settings {
        white: Some(203),
        frame_average: None,
        peak: Some(1000.),
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    output_color::start_with_target(state, settings, Pixels::Pending);
    expected = expected.wrapping_add(1);
    assert_eq!(state.capture.epoch, expected);

    assert!(output_color::stop(state).is_some());
    expected = expected.wrapping_add(1);
    assert_eq!(state.capture.epoch, expected);
}
