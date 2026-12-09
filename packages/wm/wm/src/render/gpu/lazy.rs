//! Commit-time copies into upload staging for surfaces that keep no CPU pixels.
use super::{Renderer, scene};
use crate::state::{State, Surface};
use std::io::Result;
use stilra_sys::vk::Uploads;
use wm_core::layout::Rect;

impl Renderer {
    /// Whether a commit to `surface` can go straight to its texture: the texture
    /// shows everything committed before, or the surface is already textured-only.
    pub(crate) fn takes_commits(&self, surface: &Surface) -> bool {
        let (width, height) = (surface.image_w.max(0) as u32, surface.image_h.max(0) as u32);
        let uploaded = self
            .damage
            .get(&surface.id)
            .is_none_or(|(_, damage)| damage.is_empty());

        self.canvas
            .texture_matches(surface.id, width, height, surface.alpha)
            && (surface.lazy || uploaded)
    }

    /// Packed BGRA rows of `rect` that the next frame uploads to texture `id`.
    pub(crate) fn commit_rows(&mut self, id: u32, rect: Rect) -> Result<&mut [u8]> {
        self.canvas.commit_reserve(id, scene::area(rect))
    }

    /// Reads texture `id` and its pending commits into `out`.
    pub(crate) fn read_pixels(&mut self, id: u32, out: &mut [u8]) -> Result<()> {
        self.canvas.read_texture(id, out)
    }

    /// Effects and banners read the surfaces' own pixels. HDR frames read textures and
    /// native images; surfaces that carry those never go lazy (`texture_only_ok`).
    pub(super) fn materialize_for_readers(&mut self, state: &mut State) {
        if state.effects_enabled || state.banner.is_some() {
            for index in 0..state.surfaces.len() {
                state.materialize_from(index, self);
            }
        }
    }

    pub(crate) fn discard_commits(&mut self, id: u32) {
        self.canvas.commit_discard(id);
    }
}

/// Records the copies of commits that went to staging; the texture needs no pixels.
pub(super) fn upload_commits(
    uploads: &mut Uploads<'_>,
    damage: &mut std::collections::HashMap<u32, ((i32, i32), crate::render::Damage)>,
    id: u32,
) -> Result<()> {
    uploads.gpu_upload_boundary(0);
    uploads.apply_commits(id)?;
    uploads.gpu_upload_boundary(id);
    damage.remove(&id);

    Ok(())
}

/// Makes texture `id`; true when its pixels must all be uploaded.
pub(super) fn texture(
    uploads: &mut Uploads<'_>,
    id: u32,
    (width, height): (u32, u32),
    alpha: bool,
    linear: bool,
) -> Result<bool> {
    if linear {
        uploads.linear_texture(id, width, height, alpha)
    } else {
        uploads.texture(id, width, height, alpha)
    }
}
