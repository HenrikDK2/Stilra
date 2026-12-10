//! Read-only answers from compositor state; each is a scan of `State` in memory.

use super::{AnimationState, WindowInfo};
use crate::{State, render::effects::Scene};
use wm_core::layout::Rect;

fn array(rect: Rect) -> [i32; 4] {
    [rect.x, rect.y, rect.w, rect.h]
}

/// Mapped toplevels, bottom to top as the renderer stacks them; toplevels the scene
/// does not draw (another workspace) follow, by id.
pub(super) fn windows(s: &State) -> Vec<WindowInfo> {
    let scene = Scene {
        surfaces: &s.surfaces,
        model: &s.model,
        bounds: Rect::new(0, 0, s.w, s.h),
        background: [0; 4],
        pixel_pool: None,
    };
    let toplevel = |surface: &&crate::state::Surface| surface.top.is_some() && surface.mapped;
    let mut order: Vec<u32> = scene
        .ordered()
        .filter(toplevel)
        .map(|surface| surface.id)
        .collect();
    let mut rest: Vec<u32> = s
        .surfaces
        .iter()
        .filter(toplevel)
        .map(|surface| surface.id)
        .filter(|id| !order.contains(id))
        .collect();
    rest.sort_unstable();
    order.extend(rest);

    order
        .into_iter()
        .filter_map(|id| s.surfaces.iter().find(|surface| surface.id == id))
        .map(|surface| WindowInfo {
            id: surface.id,
            app_id: surface.app_id.clone(),
            title: surface.title.clone(),
            rect: surface.rect.map(array),
            content: surface.rect.map(|_| array(surface.content())),
            drawn: surface
                .visual
                .map(|visual| array(visual.visible()))
                .or(surface.rect.map(array)),
            opacity: surface.visual.map_or(100, |visual| visual.opacity),
            floating: s.model.floating(surface.id),
            workspace: s.model.workspace_of(surface.id),
        })
        .collect()
}

pub(super) fn focused(s: &State) -> Option<u32> {
    let focused = s.focused.as_ref()?;

    s.surfaces
        .iter()
        .find(|surface| &surface.obj == focused)
        .map(|surface| surface.id)
}

pub(super) fn animation(s: &State) -> AnimationState {
    let running = s.anim.active();

    AnimationState {
        tracks: s.anim.running_tracks().collect(),
        running,
        settled: !running && s.dirty.is_empty(),
    }
}
