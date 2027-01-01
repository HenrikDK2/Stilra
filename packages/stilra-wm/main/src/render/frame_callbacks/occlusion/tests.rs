use super::*;
use crate::render::frame_callbacks::FrameCallbacksState as _;

#[stilra_unit::test]
fn a_missing_paint_root_is_only_hidden_by_a_blanked_output() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    state.pointer.cursor.source = None;

    for (index, surface) in state.surfaces.iter_mut().enumerate() {
        surface.rect = Some(Rect::new(0, 0, 16, 16));
        surface.image.w = 16;
        surface.image.h = 16;
        surface.image.alpha = false;
        surface.decoration.border = false;
        surface.order.layer = index as i8;
        surface.order.root = (index == 0).then_some(u32::MAX);
    }

    for blanked in [false, true] {
        if blanked {
            state.session.idle.outputs_off.push(state.outputs[0].id);
        }

        let mut expected = state
            .surfaces
            .iter()
            .filter(|_| blanked)
            .map(|surface| surface.id)
            .collect::<Vec<_>>();
        expected.sort_unstable();

        for dirty in [true, false] {
            if dirty {
                state.dirty.add(state.bounds());
            } else {
                state.dirty.clear();
            }

            let actual = state.occluded_ids();
            assert_eq!(actual, expected);
            state.callbacks.occlusion.recycle(actual);
            assert_eq!(state.pending_callbacks(), !blanked);
        }
    }
}

#[stilra_unit::test]
fn indexed_coverage_matches_full_stack_search_across_order_and_visibility() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    state.pointer.cursor.source = None;

    for surface in &state.surfaces {
        state
            .model
            .insert_with_geometry(surface.id, None, Some(Rect::new(0, 0, 16, 16)));
    }

    for scenario in 0..64 {
        state.surfaces.reverse();
        state.model.focus(state.surfaces[0].id);
        state.session.idle.outputs_off.clear();

        if scenario & 32 != 0 {
            state.session.idle.outputs_off.push(state.outputs[0].id);
        }

        for (index, surface) in state.surfaces.iter_mut().enumerate() {
            surface.rect = Some(Rect::new(index as i32 * (scenario & 3), 0, 16, 16));
            surface.image.w = 16;
            surface.image.h = 16;
            surface.image.alpha = index == 1 && scenario & 4 != 0;
            surface.decoration.border = false;
            surface.order.layer = 0;
            surface.order.root = (scenario & 8 != 0).then_some(surface.id);
            surface.frames.committed = usize::from(index == 0 || scenario & 16 != 0);
        }

        let scene = crate::effects::Scene {
            surfaces: &state.surfaces,
            model: &state.model,
            bounds: state.bounds(),
            background: state.desktop_pixel(),
        };
        let mut open = Vec::new();
        let mut next = Vec::new();
        let mut expected = state
            .surfaces
            .iter()
            .filter(|surface| surface.frames.committed != 0)
            .filter(|surface| {
                state.occluded(
                    surface,
                    scene.ordered(),
                    &mut open,
                    &mut next,
                    state.bounds(),
                )
            })
            .map(|surface| surface.id)
            .collect::<Vec<_>>();
        expected.sort_unstable();

        for dirty in [true, false] {
            if dirty {
                state.dirty.add(state.bounds());
            } else {
                state.dirty.clear();
            }

            let actual = state.occluded_ids();
            assert_eq!(actual, expected, "scenario={scenario} dirty={dirty}");
            state.callbacks.occlusion.recycle(actual);
        }
    }
}
