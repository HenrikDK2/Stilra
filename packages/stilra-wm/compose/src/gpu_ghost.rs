//! Closing snapshots: texture ids, uploads and drawing.

use std::io::Result;
use stilra_sys_vulkan_canvas::{Paint, Uploads};
pub use wm_commit_intake::lazy_renderer::ghost_texture;
use wm_core_api::layout::Rect;
use wm_gpu::{area, visible};
use wm_gpu_paint::primitives::{blit, border, solid};
use wm_state::State;
use wm_state::anim::ghost::Ghost;
use wm_state::picture::Placement;

/// Whether texture `id` holds a closing snapshot still animating.
pub fn ghost_shown(state: &State, id: u32) -> bool {
    state
        .render
        .anim
        .ghosts
        .iter()
        .any(|ghost| ghost_texture(ghost.snapshot) == id)
}

/// Uploads each new closing snapshot once; its pixels never change.
pub fn upload_ghosts(state: &State, uploads: &mut Uploads<'_>) -> Result<()> {
    for ghost in &state.render.anim.ghosts {
        let picture = ghost.picture();

        if ghost.textured || !picture.complete() || picture.solid.is_some() {
            continue;
        }

        let id = ghost_texture(ghost.snapshot);
        let width = picture.width as u32;
        let height = picture.height as u32;

        if uploads.texture(id, width, height, picture.alpha)? {
            let bounds = Rect::new(0, 0, picture.width, picture.height);
            uploads.write(id, area(bounds), picture.pixels, picture.solid_rows)?;
        }
    }

    Ok(())
}

/// Draws closing snapshot `ghost` at its latest animated rectangle.
pub fn draw_ghost(frame: &mut Paint<'_>, ghost: &Ghost, damage: Rect) -> Result<()> {
    let Some(visual) = ghost.drawn else {
        return Ok(());
    };

    let picture = ghost.picture();
    let place = Placement::animated(&picture, visual);
    let clip = place.tile.clip(damage);

    if !visible(clip) {
        return Ok(());
    }

    border(frame, place.outline, clip, place.border)?;

    if !ghost.textured && !picture.complete() {
        return Ok(());
    }

    let opacity = ghost.opacity(place.opacity);

    if let Some(color) = picture.solid {
        solid(frame, &place, clip, color, opacity)
    } else {
        blit(frame, ghost_texture(ghost.snapshot), &place, clip, opacity)
    }
}
