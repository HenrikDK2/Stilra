use crate::state::State;
use std::collections::HashMap;
use wm_shell_model::panel::Window;

fn normalized(pixel: i32, extent: i32) -> u32 {
    (i64::from(pixel.clamp(0, extent)) * 65535 / i64::from(extent.max(1))) as u32
}

/// Index in `State::surfaces` of each surface id, the first winning as `find` would.
pub(super) fn surface_indices(state: &State) -> HashMap<u32, usize> {
    let mut surfaces = HashMap::with_capacity(state.surfaces.len());

    for (index, surface) in state.surfaces.iter().enumerate() {
        surfaces.entry(surface.id).or_insert(index);
    }

    surfaces
}

/// `surfaces` maps each surface id to its index in `State::surfaces`.
pub(super) fn refresh_sketch(
    state: &mut State,
    workspace: usize,
    surfaces: &HashMap<u32, usize>,
) -> bool {
    let sketch = &mut state.panel.sketches[workspace];
    let floating = state.model.floating_mode(workspace);
    let mut changed = sketch.floating != floating;
    sketch.floating = floating;

    let mut count = 0;

    for (id, model_rect) in state.model.workspace_windows(workspace) {
        let Some(surface) = surfaces.get(&id).map(|&index| &state.surfaces[index]) else {
            continue;
        };

        let rect = surface.rect.unwrap_or(model_rect);
        let x = normalized(rect.x, state.w);
        let y = normalized(rect.y, state.h);
        let right = normalized(rect.x.saturating_add(rect.w), state.w);
        let bottom = normalized(rect.y.saturating_add(rect.h), state.h);
        let coordinates = [x, y, right - x, bottom - y];
        let focused = state.focused.as_ref() == Some(&surface.obj);
        let app_id = surface.window.app_id.as_deref().unwrap_or_default();

        if count == sketch.windows.len() {
            sketch.windows.push(Window::default());
            changed = true;
        }

        let window = &mut sketch.windows[count];
        let urgent = state.shell.activation.is_urgent(id);
        changed |=
            coordinates != window.rect || focused != window.focused || urgent != window.urgent;
        window.urgent = urgent;
        window.rect = coordinates;
        window.focused = focused;

        if app_id != window.app_id {
            app_id.clone_into(&mut window.app_id);
            changed = true;
        }

        count += 1;
    }

    changed |= count != sketch.windows.len();
    sketch.windows.truncate(count);

    changed
}
