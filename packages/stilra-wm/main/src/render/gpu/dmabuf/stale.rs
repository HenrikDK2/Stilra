//! Surfaces whose CPU pixels do not hold the buffer the renderer samples in place.
use super::{Imports, Sampling};
use crate::{
    commit::{dmabuf::lease::DmabufLeaseStateOps as _, scaled::gpu::ScaledGpuSurfaceOps as _},
    state::{PixelStorage, State, Surface},
};

pub(in crate::render::gpu) trait ImportsStale {
    /// A replacement renderer reads surface pixels, which in-place sampling never
    /// filled: starts the asynchronous copier import of each shown surface with
    /// stale pixels (`State::import_lease`). Until it lands the surface shows its
    /// previous pixels, or black; later commits take the copier path.
    /// `shown_only` leaves hidden surfaces stale; leaving Vulkan for good restores them all.
    fn restore_pixels(&mut self, state: &mut State, shown_only: bool);
    /// Drops state of destroyed surface `id`.
    fn forget(&mut self, id: u32);
    /// Marks `surface.pixels` as not holding the sampled buffer, sized for it.
    fn stale_pixels(&mut self, surface: &mut Surface, mode: Sampling);
}

impl ImportsStale for Imports {
    fn restore_pixels(&mut self, state: &mut State, shown_only: bool) {
        if self.stale.is_empty() {
            return;
        }

        for index in 0..state.surfaces.len() {
            let surface = &state.surfaces[index];
            let shown = surface.rect.is_some() || surface.visual.is_some();

            if shown_only && !shown || self.stale.remove(&surface.id).is_none() {
                continue;
            }

            if let Some(buffer) = surface.dma.current.clone() {
                state.import_lease(index, &buffer);
            }
        }
    }

    fn forget(&mut self, id: u32) {
        self.stale.remove(&id);
        self.shadows.remove(&id);
        self.reads.forget(id);
    }

    fn stale_pixels(&mut self, surface: &mut Surface, mode: Sampling) {
        if self.stale.insert(surface.id, mode).is_none() || surface.image.pixels.touched() {
            surface.image.solid_rows.clear();
            // GPU frames resumed after a readback (capture, lease import, software
            // frame): the pages it filled and the host buffer are dead weight until the
            // next readback maps them again.
            surface.image.pixels = PixelStorage::default();
            surface.dma.drop_spare();
        }

        // A converted surface keeps the HDR image the renderer converts its buffer as.
        if mode != Sampling::Convert
            || surface
                .image
                .hdr
                .as_ref()
                .is_some_and(|image| !image.is_gpu())
        {
            surface.image.hdr = None;
        }

        surface.resize_sampled((surface.image.w, surface.image.h));
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn stale_pixels_reclaims_repopulated_cpu_pixels_on_repeat_calls() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let mut imports = Imports::default();
        let surface = &mut state.surfaces[1];
        surface.image.w = 64;
        surface.image.h = 64;

        let mut pixels = PixelStorage::new(64 * 64 * 4);
        assert!(!pixels.touched());
        pixels[0] = 1;
        assert!(pixels.touched());
        surface.image.pixels = pixels;

        imports.stale_pixels(surface, Sampling::Gain(1.0));
        assert!(!surface.image.pixels.touched());
        assert_eq!(surface.image.pixels.resident_bytes(), 0);

        // Repeat call on untouched mapping keeps it in place without mincore work.
        let backing_before = surface.image.pixels.backing_len();
        imports.stale_pixels(surface, Sampling::Gain(1.0));
        assert!(!surface.image.pixels.touched());
        assert_eq!(surface.image.pixels.backing_len(), backing_before);

        // Simulate fallback/readback refilling CPU pixels without clearing `stale`.
        let mut refilled = PixelStorage::new(64 * 64 * 4);
        refilled[0] = 2;
        assert!(refilled.touched());
        surface.image.pixels = refilled;

        imports.stale_pixels(surface, Sampling::Gain(1.0));
        assert!(!surface.image.pixels.touched());
        assert_eq!(
            surface.image.pixels.resident_bytes(),
            0,
            "already-stale surface must still drop repopulated CPU pixels"
        );
    }
}
