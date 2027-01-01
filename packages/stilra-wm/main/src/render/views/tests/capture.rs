//! Capture freshness isolation for uninitialized multi-monitor views.
use super::*;
use crate::output::output_size::display_replaced;
use crate::output::outputs::add_outputs;
use crate::render::gpu::capture::CaptureStateOps as _;
use crate::render::views::frame::ViewsFrameState as _;

#[stilra_unit::test]
fn uninitialized_secondary_view_has_no_gpu_state() {
    let mut scene = Scene::new(1);
    let state = &mut scene.state;
    add_outputs(state, 1);
    display_replaced(state, 1, LEFT, 60_000);

    // Single-monitor / unentered state always uses State's own GPU state.
    assert!(state.views.entered_has_gpu());

    let ids: Vec<u32> = state.outputs.iter().map(|output| output.id).collect();
    state.split_views(&ids);

    // Outside in_view, home owns State.render.gpu.
    assert!(state.views.entered_has_gpu());

    // Entering the home view owns State.render.gpu; entering a secondary view whose
    // parts.gpu is still None must report false so gpu_capture_fresh cannot alias home.
    assert!(state.in_view(ids[0], |state| state.views.entered_has_gpu()));
    assert!(!state.in_view(ids[1], |state| state.views.entered_has_gpu()));
    assert!(!state.in_view(ids[1], |state| state.gpu_capture_fresh()));

    // Nested view switches preserve entered_has_gpu accurately across entry/restore.
    state.in_view(ids[0], |state| {
        assert!(state.views.entered_has_gpu());
        assert!(!state.in_view(ids[1], |state| state.views.entered_has_gpu()));
        assert!(state.views.entered_has_gpu());
    });

    // After losing view images, the secondary view remains uninitialized until redrawn.
    state.forget_view_images();
    assert!(state.in_view(ids[0], |state| state.views.entered_has_gpu()));
    assert!(!state.in_view(ids[1], |state| state.views.entered_has_gpu()));
    assert!(state.stale_areas().contains(&state.outputs[1].canvas));
}
