//! Client buffers that KMS planes show directly, and what composition skips for them.
//!
//! A surface on an overlay plane keeps its buffer as a lease (`Surface::held`) instead
//! of copying it each commit; composition neither draws it nor anything an opaque
//! overlay hides. Leaving the plane copies the lease back into surface pixels: on the
//! CPU for readable buffers; a GPU dma-buf the Vulkan renderer samples in place, else
//! through the asynchronous Vulkan copier.
use super::direct::DirectPresent;
use crate::state::State;

use wm_core::layout::Rect;

impl State {
    /// A KMS overlay plane shows surface `id` this frame, so composition skips it.
    pub(crate) fn overlay_shows(&self, id: u32) -> bool {
        self.plane_overlays()
            .any(|overlay| overlay.is_some_and(|layer| layer.id == id))
    }

    /// `rect` lies inside an opaque overlay plane: nothing composed there is visible.
    ///
    /// The planner assigns overlays only above all composed content they overlap, so
    /// every composed pixel inside an opaque overlay is hidden.
    pub(crate) fn plane_covers(&self, rect: Rect) -> bool {
        self.plane_overlays().any(|overlay| {
            overlay.is_some_and(|layer| layer.opaque && layer.rect.clip(rect) == rect)
        })
    }

    /// The layers of this frame's overlay planes; empty unless KMS shows them.
    fn plane_overlays(&self) -> impl Iterator<Item = Option<&crate::render::planes::Layer>> {
        let planner = self
            .planes
            .as_ref()
            .filter(|_| self.scanout.is_some() && !self.capture.blocks_direct());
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
