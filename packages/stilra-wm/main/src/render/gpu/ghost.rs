//! Closing snapshots: texture ids, uploads and drawing.

use super::scene::{area, blit, border, solid, visible};
use crate::animation::Ghost;
use crate::render::animated::Placement;
use crate::state::State;
use std::io::Result;
use stilra_sys_vulkan::vk::{Paint, Uploads};
use wm_core::layout::Rect;

/// High bit of a closing snapshot texture id; surface ids count up from 1.
const GHOST_TEXTURE: u32 = 1 << 31;

/// Texture id of a closing snapshot, apart from every surface id.
pub(super) fn ghost_texture(id: u32) -> u32 {
    id | GHOST_TEXTURE
}

/// Whether texture `id` holds a closing snapshot still animating.
pub(super) fn ghost_shown(state: &State, id: u32) -> bool {
    state
        .render
        .anim
        .ghosts
        .iter()
        .any(|ghost| ghost_texture(ghost.id) == id)
}

/// Uploads each new closing snapshot once; its pixels never change.
pub(super) fn upload_ghosts(state: &State, uploads: &mut Uploads<'_>) -> Result<()> {
    for ghost in &state.render.anim.ghosts {
        let picture = ghost.picture();

        if ghost.textured || !picture.complete() || picture.solid.is_some() {
            continue;
        }

        let id = ghost_texture(ghost.id);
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
pub(super) fn draw_ghost(frame: &mut Paint<'_>, ghost: &Ghost, damage: Rect) -> Result<()> {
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

    let opacity = place.opacity * (picture.multiplier as f32 / u32::MAX as f32);

    if let Some(color) = picture.solid {
        solid(frame, &place, clip, color, opacity)
    } else {
        blit(frame, ghost_texture(ghost.id), &place, clip, opacity)
    }
}
