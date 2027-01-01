//! Read-only answers from compositor state; each is a scan of `State` in memory.

use super::{AnimationState, WindowInfo};
use crate::State;
use crate::render::effects::Scene;
use wm_core::layout::Rect;

fn array(rect: Rect) -> [i32; 4] {
    [rect.x, rect.y, rect.w, rect.h]
}

/// Mapped toplevels, bottom to top as the renderer stacks them; toplevels the scene
/// does not draw (another workspace) follow, by id.
pub(super) fn windows(state: &State) -> Vec<WindowInfo> {
    let scene = Scene {
        surfaces: &state.surfaces,
        model: &state.model,
        bounds: Rect::new(0, 0, state.w, state.h),
        background: [0; 4],
    };

    let toplevel =
        |surface: &&crate::state::Surface| surface.window.toplevel.is_some() && surface.mapped;
    let mut order: Vec<u32> = scene
        .ordered()
        .filter(toplevel)
        .map(|surface| surface.id)
        .collect();
    let mut rest: Vec<u32> = state
        .surfaces
        .iter()
        .filter(toplevel)
        .map(|surface| surface.id)
        // perf-ok: small bounded `order`; linear scan beats building an index
        .filter(|id| !order.contains(id))
        .collect();
    rest.sort_unstable();
    order.extend(rest);

    order
        .into_iter()
        .filter_map(|id| state.surfaces.iter().find(|surface| surface.id == id))
        .map(|surface| WindowInfo {
            id: surface.id,
            app_id: surface.window.app_id.clone(),
            title: surface.window.title.clone(),
            rect: surface.rect.map(array),
            content: surface.rect.map(|_| array(surface.content())),
            drawn: surface
                .visual
                .map(|visual| array(visual.visible()))
                .or(surface.rect.map(array)),
            opacity: surface.visual.map_or(100, |visual| visual.opacity),
            floating: state.model.floating(surface.id),
            workspace: state.model.workspace_of(surface.id),
        })
        .collect()
}

pub(super) fn focused(state: &State) -> Option<u32> {
    let focused = state.focused.as_ref()?;

    state
        .surfaces
        .iter()
        .find(|surface| &surface.obj == focused)
        .map(|surface| surface.id)
}

pub(super) fn animation(state: &State) -> AnimationState {
    let running = state.render.anim.active();

    AnimationState {
        tracks: state.render.anim.running_tracks().collect(),
        running,
        settled: !running && state.dirty.is_empty(),
    }
}
