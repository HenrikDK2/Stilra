//! Per-frame surface membership for GPU resources. The scene itself is in
//! stacking order, so repeated id lookups there would scan it once per resource.
use wm_commit_dmabuf::sampled_surface::SampledSurfaceOps;

use super::cursor;
use super::hdr;
use super::overview;
use stilra_sys_vulkan_canvas::Canvas;
use wayland_server::Resource;
use wm_commit_pixels::scaled::downscale::ScaledDownscaleStateOps as _;
use wm_commit_pixels::scaled::texture::ScaledTextureSurfaceOps as _;
use wm_compose::gpu_ghost as ghost;
use wm_gpu_paint::banner;
use wm_gpu_paint::color;
use wm_render::hdr_shown::HdrShownState;
use wm_state::State;
use wm_state::Surface;

pub mod snapshot;

pub use wm_gpu_model::retention::Retention;

/// What each frame keeps, decided from `State`.
pub trait RetentionFrame {
    /// Records this frame's membership; returns the surface to park, if any.
    fn prepare(
        &mut self,
        state: &State,
        canvas: &Canvas,
        holds: &wm_gpu_model::holds::Holds,
    ) -> Option<usize>;
    /// Texture residency also covers frame resources that have no surface.
    /// Borrow the prepared membership and scene for this retain call only.
    fn for_frame<'a>(&'a self, state: &'a State) -> impl Fn(u32) -> bool + 'a;
}

impl RetentionFrame for Retention {
    fn prepare(
        &mut self,
        state: &State,
        canvas: &Canvas,
        holds: &wm_gpu_model::holds::Holds,
    ) -> Option<usize> {
        self.mapped.clear();
        let mut candidate = None;
        let mut now = None;
        let mut occupied = false;
        for (index, surface) in state.surfaces.iter().enumerate().filter(|(_, s)| s.mapped) {
            let keep = surface.image.solid_pixel.is_none()
                && !dma_replaces_texture(state, canvas, surface)
                && (holds.holds(surface.id)
                    || canvas.commit_pending(surface.id)
                    || keep_texture(state, surface));
            if self.parked == Some(surface.id) {
                occupied = !surface_shown(state, surface);
            } else if self.parked.is_none()
                && !self.snapshots.busy()
                && !keep
                && surface.image.solid_pixel.is_none()
                && surface.native_scaled_image().is_some()
                && !super::lazy::without_texture(surface)
                && state.can_park_downscaled(
                    surface,
                    *now.get_or_insert_with(stilra_sys::time::monotonic_ns),
                )
            {
                candidate = Some(index);
                self.parked = Some(surface.id);
                occupied = true;
            }
            self.mapped.push((surface.id, keep));
        }
        self.mapped.sort_unstable_by_key(|&(id, _)| id);
        if !occupied && self.parked.is_some() {
            self.snapshots.cancel();
            self.parked = None;
        }
        candidate
    }

    fn for_frame<'a>(&'a self, state: &'a State) -> impl Fn(u32) -> bool + 'a {
        let tuned = state.render.sdr_output.is_some();
        let pq_grid = color::hdr_cube(state).is_some();
        let overview_visible = state.render.anim.overview.visible();
        move |id| {
            (id == color::SDR_LUT && tuned)
                || (id == color::HDR_LUT && pq_grid)
                || (id == overview::CHROME_TEXTURE && overview_visible)
                || self.texture(id) == Some(true)
                || ghost::ghost_shown(state, id)
                || hdr::native_shown(state, id)
                || (id == cursor::TEXTURE && state.pointer.cursor.pass.is_some())
                || (id == banner::TEXTURE && banner::shown(state).is_some())
        }
    }
}

pub fn surface_shown(state: &State, surface: &Surface) -> bool {
    surface.rect.is_some()
        || surface.visual.is_some()
        || surface.captured
        || state.render.anim.overview.visible()
        || state.overlay_shows(surface.id)
}

/// Whether an active Vulkan-sampled dma-buf makes the ordinary `Texture` slot redundant.
pub fn dma_replaces_texture(state: &State, canvas: &Canvas, surface: &Surface) -> bool {
    let Some(buffer) = surface.dma.current.as_ref() else {
        return false;
    };
    if surface.scaling.resample
        || !surface.dma.idle()
        || surface.dma.active_copy.is_some()
        || surface.image.upload.lazy
    {
        return false;
    }

    let Some(image) = buffer.data::<wm_buffer::dmabuf::Image>() else {
        return false;
    };
    if image.map.is_some() || image.inverted {
        return false;
    }

    // A GPU-converted HDR dma-buf needs its SDR shadow texture only while shown;
    // on reveal `dmabuf::shadow::draw` regenerates it directly from the dma-buf.
    if surface.image.hdr.as_deref().is_some_and(|hdr| hdr.is_gpu()) {
        return !surface_shown(state, surface);
    }
    if surface.image.hdr.is_some() {
        return false;
    }

    // `Sampling::Gain` samples the dma-buf directly at `surface.id`, replacing any
    // ordinary uploaded texture slot.
    canvas.dmabuf_sampled(surface.id)
}

/// A hidden image can be uploaded on reveal when complete current CPU pixels remain.
pub fn keep_texture(state: &State, surface: &Surface) -> bool {
    if surface.image.upload.lazy
        || surface.image.upload.lost
        || surface.held.is_some()
        || surface.dma.current.is_some()
        || !surface.dma.idle()
        || surface.dma.active_copy.is_some()
        || surface.image.ten_bit
        || surface.image.hdr.is_some()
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

    let (width, height) = (surface.image.w, surface.image.h);
    width <= 0 || height <= 0 || surface.image.pixels.len() != width as usize * height as usize * 4
}
