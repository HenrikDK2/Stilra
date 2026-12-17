//! Per-frame surface membership for GPU resources. The scene itself is in
//! stacking order, so repeated id lookups there would scan it once per resource.

use super::{banner, color, cursor, ghost, hdr, overview};
use crate::state::{State, Surface};
use stilra_sys_vulkan::vk::Canvas;

#[cfg(feature = "unit-tests")]
mod tests;

#[derive(Default)]
pub(super) struct Retention {
    /// Mapped surface id and whether its ordinary texture must survive.
    mapped: Vec<(u32, bool)>,
}

impl Retention {
    pub(super) fn prepare(
        &mut self,
        state: &State,
        canvas: &Canvas,
        holds: &super::shm_holds::Holds,
    ) {
        self.mapped.clear();
        for surface in state.surfaces.iter().filter(|s| s.mapped) {
            let keep = surface.solid_pixel.is_none()
                && (holds.holds(surface.id)
                    || canvas.commit_pending(surface.id)
                    || keep_texture(state, surface));
            self.mapped.push((surface.id, keep));
        }
        self.mapped.sort_unstable_by_key(|&(id, _)| id);
    }

    /// Texture residency also covers frame resources that have no surface.
    /// Borrow the prepared membership and scene for this retain call only.
    pub(super) fn for_frame<'a>(&'a self, state: &'a State) -> impl Fn(u32) -> bool + 'a {
        let uses_lut = state.render.sdr_output.is_some() || color::cube(state).is_some();
        let overview_visible = state.render.anim.overview.visible();
        move |id| {
            (id == color::LUT && uses_lut)
                || (id == overview::CHROME_TEXTURE && overview_visible)
                || self.texture(id) == Some(true)
                || ghost::ghost_shown(state, id)
                || hdr::native_shown(state, id)
                || (id == cursor::TEXTURE && state.cursor.pass.is_some())
                || (id == banner::TEXTURE && banner::Texture::shown(state).is_some())
        }
    }

    /// Damage and native path history survive even if the texture does not.
    pub(super) fn texture(&self, id: u32) -> Option<bool> {
        self.mapped
            .binary_search_by_key(&id, |&(key, _)| key)
            .ok()
            .map(|index| self.mapped[index].1)
    }
}

/// A hidden image can be uploaded on reveal when complete current CPU pixels remain.
fn keep_texture(state: &State, surface: &Surface) -> bool {
    if surface.lazy
        || surface.pixels_lost
        || surface.held.is_some()
        || surface.dma.current.is_some()
        || !surface.dma.idle()
        || surface.dma.active_copy.is_some()
        || surface.ten_bit
        || surface.hdr.is_some()
        || surface.rect.is_some()
        || surface.visual.is_some()
        || surface.captured
        || state.render.anim.overview.visible()
        || state.overlay_shows(surface.id)
    {
        return true;
    }

    if surface.native_scaled_image().is_some() {
        return !surface.native_pixels_held();
    }

    let (width, height) = (surface.image_w, surface.image_h);
    width <= 0 || height <= 0 || surface.pixels.len() != width as usize * height as usize * 4
}
