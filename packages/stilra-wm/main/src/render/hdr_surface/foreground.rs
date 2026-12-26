//! Textured SDR above translucent HDR can use its own texture in the light
//! pass. Keep the SDR backdrop intact there and draw each upper texel once,
//! even across several native images.
use super::coverage::Coverage;
use crate::{
    render::image_rect,
    state::{State, Surface},
};
use wm_core::layout::Rect;

/// Only images whose ordinary blit can be reproduced by COLOR.
/// A declared opaque region only guides occlusion. COLOR still reads the
/// texture's alpha, including any transparent pixels outside that region.
pub(super) fn texture(surface: &Surface) -> bool {
    surface.image.alpha
        && surface.image.hdr.is_none()
        && surface.image.solid_pixel.is_none()
        && surface.rect.is_some()
        && surface.visual.is_none()
        && surface.scaling.placement.is_none()
        && !surface.decoration.border
        && !surface.material.force_opaque
        && surface.full_opacity()
        && surface.material.effects.blur == 0
        && surface.material.effects.frost == 0
        && surface.image.w <= stilra_sys_vulkan::vk::MAX_TEXTURE_EDGE as i32
        && surface.image.h <= stilra_sys_vulkan::vk::MAX_TEXTURE_EDGE as i32
}

#[derive(Default)]
pub(crate) struct Foregrounds {
    slots: Vec<(u32, Coverage)>,
    used: usize,
}

impl Foregrounds {
    pub(super) fn clear(&mut self) {
        self.used = 0;
    }

    pub(in crate::render) fn get(&self, id: u32) -> Option<&Coverage> {
        self.slots[..self.used]
            .iter()
            .find(|(key, _)| *key == id)
            .map(|(_, pieces)| pieces)
    }

    pub(super) fn add(&mut self, surface: &Surface, native: Rect) -> bool {
        let area = image_rect(surface);
        let cut = native.clip(area);
        if cut.is_empty() {
            return true;
        }

        let index = self.slots[..self.used]
            .iter()
            .position(|(id, _)| *id == surface.id)
            .unwrap_or_else(|| {
                if self.slots.len() == self.used {
                    self.slots.push(Default::default());
                }

                let index = self.used;
                self.used += 1;
                self.slots[index].0 = surface.id;
                self.slots[index].1.clear();
                index
            });
        self.slots[index].1.cut(area, cut)
    }
}

pub(super) struct Stack {
    pub above: Rect,
    pub fits: bool,
    pub filtered: bool,
    pub replay: bool,
}

/// Classify the SDR draws above the native image. Only translucent images
/// need a partition between native and shadow draws.
pub(super) fn stack<'a>(
    state: &State,
    surface: &Surface,
    area: Rect,
    uppers: impl Iterator<Item = &'a Surface>,
    mut partition: Option<&mut Coverage>,
    textures: bool,
) -> Stack {
    let translucent = partition.is_some();
    let mut fits = true;
    let mut above = Rect::default();
    let mut include = |overlap: Rect| {
        if !overlap.is_empty() {
            above = above.union(overlap);
            fits = fits
                && (partition
                    .as_deref_mut()
                    .is_none_or(|pieces| pieces.cut(area, overlap)));
        }
    };
    let mut filtered = false;
    let mut replay = false;
    for upper in uppers {
        let Some(place) = crate::render::animated::Placement::of(upper) else {
            continue;
        };

        let overlap = place.tile.clip(area);
        if overlap.is_empty() || state.overlay_shows(upper.id) {
            continue;
        }

        let backdrop = state.render.effects_enabled
            && (upper.material.effects.blur > 0 || upper.material.effects.frost > 0);
        let transparent = upper.image.solid_pixel == Some([0; 4])
            || place.opacity == 0.
            || (state.render.effects_enabled
                && (upper.material.effects.opacity == 0
                    || upper.hints.alpha_modifier.current() == 0));
        if transparent
            && !upper.decoration.border
            && !backdrop
            && !(state.render.effects_enabled && upper.material.force_opaque)
        {
            continue;
        }

        if place.image.clip(place.content).clip(overlap) == overlap
            && upper
                .image
                .hdr
                .as_deref()
                .and_then(super::Image::output_path)
                .is_some()
        {
            continue;
        }

        if textures && translucent && texture(upper) {
            replay = true;
            continue;
        }

        include(overlap);
        filtered |= backdrop;
    }

    if let Some(banner) = &state.overlays.banner {
        include(banner.rect.clip(area));
    }
    if let Some(flash) = state.bell_flash_rect() {
        include(flash.clip(area));
    }

    // Closing snapshots follow normal windows in scene::paint_rects.
    if surface.order.layer <= 0 {
        for visual in state
            .render
            .anim
            .ghosts
            .iter()
            .filter_map(|ghost| ghost.drawn)
        {
            include(visual.tile.clip(area));
        }

        if surface.order.root.is_none()
            && let Some(preview) = state.tile_preview_bounds()
        {
            include(preview.clip(area));
        }
    }

    Stack {
        above,
        fits,
        filtered,
        replay,
    }
}
