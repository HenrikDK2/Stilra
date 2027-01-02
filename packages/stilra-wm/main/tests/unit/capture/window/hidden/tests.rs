//! Real resources; the completed renderer watermark is injected without Vulkan.

use crate::render::gpu::callbacks::test_client::{Event, Wire};
use wm_capture_ops::window::hidden::HiddenWindowCapture as _;
use wm_gpu_paint::callbacks::GpuCallbacksCrateState;
use wm_window::surface_outputs::SurfaceOutputsState as _;

fn counts(wire: &Wire) -> (usize, usize, usize, usize) {
    let surface = &wire.state.surfaces[0];
    (
        surface.frames.callbacks.len(),
        surface.frames.committed,
        surface.frames.submitted,
        surface.frames.completed,
    )
}

#[stilra_unit::test]
fn hidden_capture_waits_for_a_completed_display_prefix() {
    let mut wire = Wire::new();
    wire.callback(0, 1);
    wire.commit(0);
    wire.state.clock.presentation_seq = 41;
    // The display fence completed, but its output timer has not fired.
    wire.state.surfaces[0].frames.completed = 1;

    wire.feedback(0, 2);
    wire.callback(0, 2);
    wire.commit(0);
    wire.callback(0, 3);
    wire.pump();
    wire.state.surfaces[0].rect = None;
    wire.state.surfaces[0].captured = true;
    wire.state
        .sync_surface_outputs(wm_dispatch_base::output_globals::output_id);
    assert_eq!(counts(&wire), (3, 2, 0, 1));

    wire.state.present_hidden(0);
    // Capture presentation proceeds while display-owned callbacks remain queued.
    assert_eq!(wire.events(), [Event::Sync(2), Event::Presented(2, 41)]);
    assert_eq!(counts(&wire), (3, 2, 0, 1));
    assert_ne!(wire.state.pending_headless_outputs(), 0);

    wire.state
        .headless_tick_output(0, wm_dispatch_base::output_globals::output_id);
    assert_eq!(wire.events(), [Event::Callback(1)]);
    assert_eq!(counts(&wire), (2, 1, 0, 0));
    wire.state.present_hidden(0);
    assert_eq!(wire.events(), [Event::Callback(2)]);
    assert_eq!(counts(&wire), (1, 0, 0, 0));
    wire.state.present_hidden(0);
    wire.state
        .headless_tick_output(0, wm_dispatch_base::output_globals::output_id);
    assert!(wire.events().is_empty());

    wire.commit(0);
    wire.state.present_hidden(0);
    assert_eq!(wire.events(), [Event::Callback(3)]);
    assert_eq!(counts(&wire), (0, 0, 0, 0));
    wire.state.present_hidden(0);
    assert!(wire.events().is_empty());
}
