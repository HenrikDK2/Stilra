//! HDR images of dma-bufs the Vulkan renderer converts in place
//! (`gpu::dmabuf::Sampling::Convert`). They hold no native pixels: `plan`
//! still picks their path, the renderer draws their SDR shadow and their
//! output-space image from the buffer itself, and readers that need pixels
//! read the buffer back first (`gpu::dmabuf::capture_pixels`).
use super::{Image, hdr_content};
use crate::commit::dmabuf::renderer_damage::GpuDamageRenderer;
use crate::{
    commit::color::ColorStateOps as _, render::views::frame::ViewsFrameState as _, state::State,
};
use stilra_color::ColorDescription;
use wm_core::layout::Rect;

/// Keeps the HDR image of a sampled surface `index` in step with how the
/// renderer draws it: a pixel-less image while it converts, none otherwise.
pub(super) fn sampled(state: &mut State, index: usize) {
    let converts =
        crate::commit::dmabuf::sampled::converts(&state.render.gpu, &state.surfaces[index]);
    sampled_with(state, index, converts);
}

/// Updates surface `index`'s HDR image to reflect whether the renderer converts its buffer.
pub(crate) fn sampled_with(state: &mut State, index: usize, converts: bool) {
    let w = &state.surfaces[index];
    let src = if w.x.client.is_some() {
        ColorDescription::default()
    } else {
        *state.surface_color(w)
    };

    let w = &mut state.surfaces[index];
    let full = Rect::new(0, 0, w.image.w, w.image.h);

    if !converts || !w.mapped {
        if w.image.hdr.take_if(|image| image.gpu).is_some() {
            w.damage.add(full);
        }

        return;
    }

    let image = w.image.hdr.get_or_insert_with(|| {
        w.damage.add(full);
        Box::new(Image::new(src))
    });

    if !image.gpu {
        image.gpu = true;
        image.read_white = None;
        image.raw = Default::default();
        image.raw_rows = Vec::new();
        w.damage.add(full);
    }

    if image.source != src {
        if !hdr_content(&src) {
            image.path.set(None);
        }

        image.source = src;
        image.fallback = None;
        w.damage.add(full);
    }

    state.hdr.active |= hdr_content(&src);
}

/// Re-schedules stale landed relative half-float PQ readbacks visible on the active view.
pub(super) fn reread_stale_half_floats(
    state: &mut State,
    mut reread: impl FnMut(&mut State, usize) -> bool,
) {
    let drawn = state.drawn_area();
    let several = state.views.several();
    let mut pending = Vec::new();
    for (index, surface) in state.surfaces.iter().enumerate() {
        let Some(place) = crate::render::animated::Placement::of(surface) else {
            continue;
        };
        if several && place.image.clip(place.content).clip(drawn).is_empty() {
            continue;
        }
        let Some(image) = surface.image.hdr.as_deref() else {
            continue;
        };
        if !image.is_gpu() && image.read_white_mismatch(super::shadow_white(state, surface)) {
            pending.push(index);
        }
    }

    for index in pending {
        reread(state, index);
    }
}

/// Marks cached CPU HDR shadows stale after an output reference-white or HDR mode change,
/// drops cached filtered backdrops, and re-schedules stale relative half-float PQ readbacks.
pub(crate) fn invalidate_shadows(state: &mut State) {
    if let Some(gpu) = &mut state.render.gpu {
        gpu.clear_blur_caches();
    }

    for surface in &mut state.surfaces {
        if let Some(image) = surface.image.hdr.as_deref_mut()
            && hdr_content(&image.source)
        {
            image.stale = true;
        }
    }

    reread_stale_half_floats(
        state,
        crate::commit::dmabuf::sampled::half_float::reread_half_float,
    );
}
