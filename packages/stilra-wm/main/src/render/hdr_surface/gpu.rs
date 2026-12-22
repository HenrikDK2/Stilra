//! HDR images of dma-bufs the Vulkan renderer converts in place
//! (`gpu::dmabuf::Sampling::Convert`). They hold no native pixels: `plan`
//! still picks their path, the renderer draws their SDR shadow and their
//! output-space image from the buffer itself, and readers that need pixels
//! read the buffer back first (`gpu::dmabuf::capture_pixels`).
use super::{Image, hdr_content};
use crate::state::State;
use stilra_color::ColorDescription;
use wm_core::layout::Rect;

impl Image {
    /// Whether the renderer converts this surface's buffer; no native pixels.
    pub(crate) fn is_gpu(&self) -> bool {
        self.gpu
    }
}

/// Keeps the HDR image of a sampled surface `index` in step with how the
/// renderer draws it: a pixel-less image while it converts, none otherwise.
pub(super) fn sampled(state: &mut State, index: usize) {
    let w = &state.surfaces[index];
    let converts = crate::gpu::dmabuf::converts(&state.render.gpu, w);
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
        *image.output.get_mut() = None;
        w.damage.add(full);
    }

    state.hdr.active |= hdr_content(&src);
}
