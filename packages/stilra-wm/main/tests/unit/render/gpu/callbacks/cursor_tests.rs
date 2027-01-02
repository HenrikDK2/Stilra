use wm_gpu_paint::callbacks::{GpuCallbacksCrateState, GpuCallbacksState, complete, submit};
use wm_render::frame_callbacks::FrameCallbacksState as _;
use wm_window::outputs::add_outputs;

#[stilra_unit::test]
fn unplaced_cursor_uses_primary_cadence_even_with_an_assigned_output() {
    let (mut display, mut state, mut client) = crate::backend::kms::tests::timing::cursor_state();
    add_outputs(&mut state, 1);
    state.outputs[1].refresh_mhz = 144_000;
    state.surfaces[0].output = Some(state.outputs[1].id);
    assert_eq!(
        state.pending_headless_outputs(),
        wm_state::output_bit(state.outputs[0].id)
    );
    state.headless_tick_output(1, wm_dispatch_base::output_globals::output_id);
    client.assert_done(&mut display, &[]);
    state.headless_tick_output(0, wm_dispatch_base::output_globals::output_id);
    client.assert_done(&mut display, &[0]);
    assert_eq!(state.surfaces[0].frames.committed, 0);
}

#[stilra_unit::test]
fn cursor_surface_callbacks_complete_in_gpu_callbacks() {
    let (mut display, mut state, mut client) = crate::backend::kms::tests::timing::cursor_state();

    assert_ne!(state.pending_headless_outputs(), 0);
    submit(&mut state);
    assert_eq!(state.surfaces[0].frames.submitted, 1);
    assert_eq!(state.surfaces[1].frames.submitted, 0);
    assert!(complete(
        &mut state,
        Some(60),
        wm_dispatch_base::output_globals::output_id
    ));
    assert_eq!(state.surfaces[0].frames.completed, 1);
    client.assert_done(&mut display, &[]);
    state.headless_tick_output(0, wm_dispatch_base::output_globals::output_id);
    assert_eq!(state.surfaces[0].frames.committed, 0);
    assert!(state.surfaces[0].frames.callbacks.is_empty());
    assert_eq!(state.surfaces[1].frames.committed, 1);
    client.assert_done(&mut display, &[0]);
}

#[stilra_unit::test]
fn cursor_surface_callbacks_complete_without_gpu() {
    let (mut display, mut state, mut client) = crate::backend::kms::tests::timing::cursor_state();

    assert!(state.pending_callbacks());
    state.headless_tick(60, wm_dispatch_base::output_globals::output_id);
    assert_eq!(state.surfaces[0].frames.committed, 0);
    assert_eq!(state.surfaces[1].frames.committed, 1);
    client.assert_done(&mut display, &[0]);
}
