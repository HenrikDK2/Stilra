//! Client buffers that KMS planes show directly, and what composition skips for them.
//!
//! A surface on an overlay plane keeps its buffer as a lease (`Surface::held`) instead
//! of copying it each commit; composition neither draws it nor anything an opaque
//! overlay hides. Leaving the plane copies the lease back into surface pixels: on the
//! CPU for readable buffers; a GPU dma-buf the Vulkan renderer samples in place, else
//! through the asynchronous Vulkan copier.
use crate::direct::DirectSurface;
use wm_commit_model::direct::DirectPresent;
use wm_commit_pixels::dmabuf::lease::DmabufLeaseStateOps as _;
use wm_commit_pixels::dmabuf::lease::trace_import;
use wm_render::hdr_shown::HdrShownState;
use wm_state::State;
use wm_trace_model::Event;
use wm_trace_model::PresentPath;

/// Plane lease behaviour of the compositor.
pub trait PlaneLeaseState {
    fn restore_refused_scanout_leases(&mut self, client: bool);
    /// Ends direct present for surface `index`. A readable lease is copied into surface
    /// pixels now (true when that copied a dma-buf); a GPU lease starts an asynchronous
    /// Vulkan import that `State::ready_dma` applies, so the main thread never waits.
    fn restore_lease(&mut self, index: usize) -> bool;
}

impl PlaneLeaseState for State {
    fn restore_refused_scanout_leases(&mut self, client: bool) {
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

    fn restore_lease(&mut self, index: usize) -> bool {
        let surface = &mut self.surfaces[index];

        if !surface.held.as_ref().is_some_and(DirectPresent::is_gpu) {
            return surface.restore_direct();
        }

        let Some(lease) = surface.held.take() else {
            return false;
        };

        // The Vulkan renderer samples the buffer in place: no import, no stale frame.
        if wm_commit_intake::sampled::adopt(self, index, lease.buffer()) {
            if let Some(rect) = self.surfaces[index].rect {
                self.dirty.add(rect);
            }

            return false;
        }

        self.import_lease(index, lease.buffer());

        false
    }
}

/// Plane lease behaviour of the compositor.
pub trait PlaneLeasePeerState {
    fn restore_composing_leases(&mut self, direct_index: Option<usize>);
}

impl PlaneLeasePeerState for State {
    fn restore_composing_leases(&mut self, direct_index: Option<usize>) {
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
                let full = wm_core_api::damage::Damage::full(surface.image.w, surface.image.h);
                let pending = std::mem::replace(&mut surface.damage, full);
                wm_commit_pixels::hdr_import::import(self, index);
                self.surfaces[index].damage = pending;
            }
        }
    }
}
