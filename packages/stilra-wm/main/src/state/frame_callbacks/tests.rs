use super::*;

#[stilra_unit::test]
fn hidden_waiter_ids_survive_surface_reordering_and_changed_coverage() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    state.cursor.source = None;

    for (index, surface) in state.surfaces.iter_mut().enumerate() {
        surface.rect = Some(Rect::new(0, 0, 16, 16));
        surface.image_w = 16;
        surface.image_h = 16;
        surface.alpha = false;
        surface.border = false;
        surface.stack = index as i8;
        surface.stack_root = None;
    }

    state.idle.outputs_off.push(state.outputs[0].id);
    state.dirty.clear();
    let mut ids = state
        .surfaces
        .iter()
        .map(|surface| surface.id)
        .collect::<Vec<_>>();
    ids.sort_unstable();
    let hidden = state.occluded_ids();
    assert_eq!(hidden, ids);
    state.occlusion.recycle(hidden);
    assert!(!state.pending_callbacks());

    state.surfaces.reverse();
    let hidden = state.occluded_ids();
    assert_eq!(hidden, ids);
    state.occlusion.recycle(hidden);
    assert!(!state.pending_callbacks());

    state.idle.outputs_off.clear();
    assert!(state.pending_callbacks());
    state.surfaces[0].committed_callbacks = 0;
    let hidden = state.occluded_ids();
    assert_eq!(hidden, [state.surfaces[1].id]);
    state.occlusion.recycle(hidden);
    assert!(!state.pending_callbacks());

    state.surfaces[0].rect = Some(Rect::new(1, 0, 16, 16));
    let hidden = state.occluded_ids();
    assert!(hidden.is_empty());
    state.occlusion.recycle(hidden);
    assert!(state.pending_callbacks());
    state.surfaces[1].committed_callbacks = 0;
    assert!(!state.pending_callbacks());
}
