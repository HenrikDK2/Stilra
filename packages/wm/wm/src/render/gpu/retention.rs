//! Per-frame surface membership for GPU resources. The scene itself is in
//! stacking order, so repeated id lookups there would scan it once per resource.

use crate::state::{State, Surface};
use stilra_sys_vulkan::vk::Canvas;

#[derive(Default)]
pub(super) struct Retention {
    /// Mapped surface id and whether its ordinary texture must survive.
    mapped: Vec<(u32, bool)>,
}

impl Retention {
    pub(super) fn prepare(&mut self, state: &State, canvas: &Canvas) {
        self.mapped.clear();
        for surface in state.surfaces.iter().filter(|s| s.mapped) {
            let keep = surface.solid_pixel.is_none() && keep_texture(state, canvas, surface);
            self.mapped.push((surface.id, keep));
        }
        self.mapped.sort_unstable_by_key(|&(id, _)| id);
    }

    /// Damage and native path history survive even if the texture does not.
    pub(super) fn texture(&self, id: u32) -> Option<bool> {
        self.mapped
            .binary_search_by_key(&id, |&(key, _)| key)
            .ok()
            .map(|index| self.mapped[index].1)
    }
}

/// A hidden surface with CPU pixels can discard a texture it must replace on show.
fn keep_texture(state: &State, canvas: &Canvas, surface: &Surface) -> bool {
    if surface.lazy
        || surface.rect.is_some()
        || surface.visual.is_some()
        || surface.captured
        || state.render.anim.overview.visible()
        || state.overlay_shows(surface.id)
    {
        return true;
    }

    let native = surface.native_scaled_image();
    let (width, height) = native.map_or((surface.image_w, surface.image_h), |image| {
        (image.width, image.height)
    });
    let alpha = surface.alpha && !(state.render.effects_enabled && surface.force_opaque);

    canvas.texture_matches(
        surface.id,
        width.max(0) as u32,
        height.max(0) as u32,
        alpha,
        native.is_some(),
    )
}
