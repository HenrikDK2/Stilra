//! Surfaces whose CPU pixels do not hold the buffer the renderer samples in place.
use super::{Imports, Sampling};
use crate::state::{PixelStorage, State, Surface};

impl Imports {
    /// A replacement renderer reads surface pixels, which in-place sampling never
    /// filled: starts the asynchronous copier import of each shown surface with
    /// stale pixels (`State::import_lease`). Until it lands the surface shows its
    /// previous pixels, or black; later commits take the copier path.
    /// `shown_only` leaves hidden surfaces stale; leaving Vulkan for good restores them all.
    pub(in super::super) fn restore_pixels(&mut self, state: &mut State, shown_only: bool) {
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

    /// Drops state of destroyed surface `id`.
    pub(in super::super) fn forget(&mut self, id: u32) {
        self.stale.remove(&id);
        self.shadows.remove(&id);
        self.reads.forget(id);
    }

    /// Marks `surface.pixels` as not holding the sampled buffer, sized for it.
    pub(super) fn stale_pixels(&mut self, surface: &mut Surface, mode: Sampling) {
        if self.stale.insert(surface.id, mode).is_none() {
            surface.solid_rows.clear();
            // GPU frames resumed after a readback (capture, lease import, software
            // frame): the pages it filled and the host buffer are dead weight until the
            // next readback maps them again.
            surface.pixels = PixelStorage::default();
            surface.dma.drop_spare();
        }

        // A converted surface keeps the HDR image the renderer converts its buffer as.
        if mode != Sampling::Convert || surface.hdr.as_ref().is_some_and(|image| !image.is_gpu()) {
            surface.hdr = None;
        }

        surface.resize_sampled((surface.image_w, surface.image_h));
    }
}
