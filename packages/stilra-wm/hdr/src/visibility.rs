//! Whether HDR content is on screen.

use wm_commit::color::ColorStateOps as _;
use wm_core_api::layout::Rect;
use wm_render::frame_callbacks::occlusion::FrameCallbacksOcclusionState as _;
use wm_render::image_rect;
use wm_scene::pixels::hdr_content;
use wm_state::State;

/// Whether a visible surface whose image description is HDR content (`hdr_content`:
/// PQ, HLG, wider gamut or extended range, set through the colour-management
/// protocol) overlaps `area`, the canvas of one output. Read from the description,
/// not the converted image, so it holds in SDR signalling and for dmabuf clients.
/// A locked session shows none: the lock covers it.
pub fn content_on(state: &State, area: Rect) -> bool {
    !state.session.lock.locked()
        && state.surfaces.iter().any(|w| {
            if w.rect.is_none() || !w.mapped || w.x.client.is_some() {
                return false;
            }

            let overlap = image_rect(w).clip(area);
            !overlap.is_empty()
                && hdr_content(state.surface_color(w))
                && !state.occluded_on(w, overlap)
        })
}

/// Hdr behaviour of the compositor.
pub trait HdrState {
    /// Notes whether a shown or captured window has HDR content, once every window has its place.
    fn note_hdr_visibility(&mut self);
}

impl HdrState for State {
    fn note_hdr_visibility(&mut self) {
        self.hdr.active = self.surfaces.iter().any(|surface| {
            (surface.rect.is_some() || surface.visual.is_some() || surface.captured)
                && surface
                    .image
                    .hdr
                    .as_ref()
                    .is_some_and(|image| hdr_content(&image.source))
        });
    }
}
