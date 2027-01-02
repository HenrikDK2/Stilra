use wm_core::layout::Rect;
use wm_gpu_paint::callbacks::GpuCallbacksState;
use wm_render::frame_callbacks::FrameCallbacksState;

#[stilra_unit::test]
fn hidden_waiter_ids_survive_surface_reordering_and_changed_coverage() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    state.pointer.cursor.source = None;

    for (index, surface) in state.surfaces.iter_mut().enumerate() {
        surface.rect = Some(Rect::new(0, 0, 16, 16));
        surface.image.w = 16;
        surface.image.h = 16;
        surface.image.alpha = false;
        surface.decoration.border = false;
        surface.order.layer = index as i8;
        surface.order.root = None;
    }

    state.session.idle.outputs_off.push(state.outputs[0].id);
    state.dirty.clear();
    let mut ids = state
        .surfaces
        .iter()
        .map(|surface| surface.id)
        .collect::<Vec<_>>();
    ids.sort_unstable();
    let hidden = state.occluded_ids();
    assert_eq!(hidden, ids);
    state.callbacks.occlusion.recycle(hidden);
    assert!(!state.pending_callbacks());

    state.surfaces.reverse();
    let hidden = state.occluded_ids();
    assert_eq!(hidden, ids);
    state.callbacks.occlusion.recycle(hidden);
    assert!(!state.pending_callbacks());

    state.session.idle.outputs_off.clear();
    assert!(state.pending_callbacks());
    state.surfaces[0].frames.committed = 0;
    let hidden = state.occluded_ids();
    assert_eq!(hidden, [state.surfaces[1].id]);
    state.callbacks.occlusion.recycle(hidden);
    assert!(!state.pending_callbacks());

    state.surfaces[0].rect = Some(Rect::new(1, 0, 16, 16));
    let hidden = state.occluded_ids();
    assert!(hidden.is_empty());
    state.callbacks.occlusion.recycle(hidden);
    assert!(state.pending_callbacks());
    state.surfaces[1].frames.committed = 0;
    assert!(!state.pending_callbacks());
}

#[stilra_unit::test]
fn callbacks_drain_clears_completed_callbacks_and_prevents_underflow() {
    let (mut display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let surface = &mut state.surfaces[0];
    surface.rect = Some(Rect::new(0, 0, 16, 16));
    surface.image.w = 16;
    surface.image.h = 16;
    let count = surface.frames.committed;
    assert!(count > 0);
    surface.frames.completed = count;
    surface.frames.submitted = count;

    state.callbacks(Some(60), wm_dispatch_base::output_globals::output_id);
    display.flush_clients().unwrap();

    let surface = &state.surfaces[0];
    assert_eq!(surface.frames.committed, 0);
    assert_eq!(surface.frames.completed, 0);
    assert_eq!(surface.frames.submitted, 0);

    // Subsequent headless tick must not underflow `committed -= completed`.
    state.headless_tick(60, wm_dispatch_base::output_globals::output_id);
    assert_eq!(state.surfaces[0].frames.committed, 0);
    assert_eq!(state.surfaces[0].frames.completed, 0);
}

#[stilra_unit::test]
fn hidden_surface_with_completed_callbacks_is_pending_and_not_stranded() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    state.pointer.cursor.source = None;
    for surface in &mut state.surfaces {
        surface.rect = None;
    }

    let count = state.surfaces[0].frames.committed;
    assert!(count > 0);
    state.surfaces[0].frames.completed = count;
    state.surfaces[1].frames.committed = 0;

    assert!(
        state.pending_callbacks(),
        "completed callbacks on a now-hidden surface must still trigger a tick"
    );

    state.callbacks(Some(60), wm_dispatch_base::output_globals::output_id);

    assert_eq!(state.surfaces[0].frames.completed, 0);
    assert_eq!(state.surfaces[0].frames.committed, 0);
    assert!(!state.pending_callbacks());
}
