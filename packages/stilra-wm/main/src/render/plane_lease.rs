//! Client buffers that KMS planes show directly, and what composition skips for them.
//!
//! A surface on an overlay plane keeps its buffer as a lease (`Surface::held`) instead
//! of copying it each commit; composition neither draws it nor anything an opaque
//! overlay hides. Leaving the plane copies the lease back into surface pixels: on the
//! CPU for readable buffers; a GPU dma-buf the Vulkan renderer samples in place, else
//! through the asynchronous Vulkan copier.
use super::direct::{DirectPresent, PresentPath, trace_import};
use crate::state::State;
use crate::trace::Event;

impl State {
    pub(crate) fn restore_refused_scanout_leases(&mut self, client: bool) {
        let Some(presented) = &self.direct.presented else {
            self.restore_composing_leases(None);
            return;
        };

        if !client && !presented.is_shm() {
            self.direct.presented = None;
            self.direct.path = Some(PresentPath::Compose);
            self.direct.async_flip = false;
            self.trace.push(Event::Present(PresentPath::Compose));
            self.restore_composing_leases(None);
        } else {
            let keep = self.surfaces.iter().position(|surface| {
                surface
                    .held
                    .as_ref()
                    .is_some_and(|held| held.buffer() == presented.buffer())
            });
            self.restore_composing_leases(keep);
        }
    }

    pub(super) fn restore_composing_leases(&mut self, direct_index: Option<usize>) {
        for index in 0..self.surfaces.len() {
            let surface = &self.surfaces[index];
            let leased = surface.held.is_some()
                && !self.overlay_shows(surface.id)
                && surface.output.is_none_or(|output| self.views.draws(output));

            if Some(index) != direct_index && leased {
                if self.restore_lease(index) {
                    trace_import(&mut self.trace, self.surfaces[index].id);
                }

                // Restore the full current image without consuming damage already
                // received for the next wl_surface.commit.
                let surface = &mut self.surfaces[index];
                let full = super::Damage::full(surface.image.w, surface.image.h);
                let pending = std::mem::replace(&mut surface.damage, full);
                super::hdr_surface::import(self, index);
                self.surfaces[index].damage = pending;
            }
        }
    }

    /// A KMS overlay plane shows surface `id` this frame, so composition skips it.
    pub(crate) fn overlay_shows(&self, id: u32) -> bool {
        self.plane_overlays()
            .any(|overlay| overlay.is_some_and(|layer| layer.id == id))
    }

    /// The layers of this frame's overlay planes; empty unless KMS shows them.
    fn plane_overlays(&self) -> impl Iterator<Item = Option<&crate::render::planes::Layer>> {
        let planner = self
            .direct
            .planes
            .as_ref()
            .filter(|_| self.direct.scanout.is_some() && !self.capture.blocks_direct());
        let plan = planner.and_then(|planner| planner.current());

        plan.into_iter()
            .flat_map(|plan| plan.overlays)
            .flatten()
            .map(move |overlay| planner.and_then(|planner| planner.layer(overlay.surface)))
    }

    /// Ends direct present for surface `index`. A readable lease is copied into surface
    /// pixels now (true when that copied a dma-buf); a GPU lease starts an asynchronous
    /// Vulkan import that `State::ready_dma` applies, so the main thread never waits.
    pub(crate) fn restore_lease(&mut self, index: usize) -> bool {
        let surface = &mut self.surfaces[index];

        if !surface.held.as_ref().is_some_and(DirectPresent::is_gpu) {
            return surface.restore_direct();
        }

        let Some(lease) = surface.held.take() else {
            return false;
        };

        // The Vulkan renderer samples the buffer in place: no import, no stale frame.
        if crate::gpu::dmabuf::adopt(self, index, lease.buffer()) {
            if let Some(rect) = self.surfaces[index].rect {
                self.dirty.add(rect);
            }

            return false;
        }

        self.import_lease(index, lease.buffer());

        false
    }
}
