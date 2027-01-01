//! Reconstruct the scene below a filtered surface, including its sampling halo.
use super::super::lazy;
use super::background;
use super::draw;
use super::effects;
use std::io::Result;
use stilra_sys_vulkan_canvas::Paint;
use wm_commit::hints::HintsSurfaceOps as _;
use wm_core_api::layout::Rect;
use wm_gpu::area;
use wm_gpu::visible;
use wm_gpu_model::blur::Backdrops;
use wm_render::hdr_shown::HdrShownState;
use wm_state::State;
use wm_state::Surface;
use wm_state::picture::Placement;

/// Every sample in the clipped layer will be covered by the wallpaper blit.
fn covers(wall: &Surface, place: &Placement, source: Rect) -> bool {
    wall.wallpaper_source()
        && wall.visual.is_none()
        && !wall.image.alpha
        && wall.full_opacity()
        && wall.image.solid_pixel.is_none()
        && !wall.material.force_opaque
        && wall.dma.current.is_none()
        && !lazy::without_texture(wall)
        && place.border.is_none()
        && place
            .tile
            .clip(place.content)
            .clip(place.image)
            .clip(source)
            == source
}

/// Direct sampling needs a lone wallpaper. Other windows require the layer.
pub fn opaque_wallpaper(state: &State, target: u32, source: Rect) -> Option<(u32, Rect)> {
    let mut walls = effects::scene(state)
        .ordered()
        .take_while(|s| s.id != target)
        .filter(|s| !state.overlay_shows(s.id))
        .filter_map(|s| Some((s, Placement::of(s)?)))
        .filter(|(_, place)| visible(place.tile.clip(source)));
    let (wall, place) = walls.next()?;
    (covers(wall, &place, source) && walls.next().is_none()).then_some((wall.id, place.image))
}

/// Paint the lower stack with inactive borders and each surface's own backdrop.
/// Returns whether we recorded the initial desktop fill.
pub fn paint_below(
    state: &State,
    frame: &mut Paint<'_>,
    target: &Surface,
    source: Rect,
    backdrops: &Backdrops,
) -> Result<bool> {
    let scene = effects::scene(state);
    let mut lower = scene
        .ordered()
        .take_while(|surface| surface.id != target.id)
        .peekable();

    // PERF: vk-backdrop-fill — the first blit replaces the entire fill, even
    // under translucent clients. See wallpaper_replaces_only_a_fully_covered_backdrop_fill.
    // opt-switch: owner=gpu since=2026-12-20
    let covered = stilra_sys::opt!("vk-backdrop-fill")
        && lower.peek().is_some_and(|wall| {
            wall.image.hdr.is_none()
                && !state.overlay_shows(wall.id)
                && Placement::of(wall).is_some_and(|place| covers(wall, &place, source))
                && frame.opaque_blit(wall.id)
        });
    if covered {
        stilra_sys::opt_active!("vk-backdrop-fill");
    } else {
        frame.fill_sdr(area(source), background(scene.background))?;
    }

    for surface in lower {
        draw(state, frame, surface, source, Some(backdrops), false)?;
    }

    Ok(!covered)
}
