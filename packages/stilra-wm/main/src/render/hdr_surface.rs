use crate::commit::color::ColorStateOps as _;
use crate::render::frame_callbacks::occlusion::FrameCallbacksOcclusionState as _;
#[cfg(feature = "unit-tests")]
use wm_gpu_paint::foreground;
#[cfg(feature = "unit-tests")]
mod gpu_tests;
pub(crate) use wm_scene::pixels::hdr_content;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_scene::pixels::{sdr_description, shadow_white};
#[cfg(feature = "unit-tests")]
mod paths;
#[cfg(feature = "unit-tests")]
mod pixels;
use super::image_rect;
#[cfg(feature = "unit-tests")]
use crate::state::PixelStorage;
use crate::state::State;

#[cfg(feature = "unit-tests")]
use stilra_color::ColorDescription;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::hdr_import::import;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::hdr_import::sampled_with as mark_gpu_sampled;
pub(crate) use wm_commit_pixels::hdr_import::{begin, import_with};
use wm_core::layout::Rect;
pub(crate) use wm_hdr::gpu::invalidate_shadows;
#[cfg(feature = "unit-tests")]
use wm_hdr::gpu::reread_stale_half_floats;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_hdr::paths::plan;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_hdr::paths::plan_unified;

#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_model::hdr_image::Image;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_model::hdr_image::Path;
pub(crate) use wm_commit_model::hdr_image::ReadWhite;

/// Whether a visible surface whose image description is HDR content (`hdr_content`:
/// PQ, HLG, wider gamut or extended range, set through the colour-management
/// protocol) overlaps `area`, the canvas of one output. Read from the description,
/// not the converted image, so it holds in SDR signalling and for dmabuf clients.
/// A locked session shows none: the lock covers it.
pub(crate) fn content_on(state: &State, area: Rect) -> bool {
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
pub(crate) trait HdrState {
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
