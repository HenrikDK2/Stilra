//! Surfaces whose CPU pixels do not hold the buffer the renderer samples in place.
use wm_commit_pixels::dmabuf::lease::DmabufLeaseStateOps as _;
use wm_gpu_model::dmabuf::Imports;
use wm_state::State;

pub trait ImportsStale {
    /// A replacement renderer reads surface pixels, which in-place sampling never
    /// filled: starts the asynchronous copier import of each shown surface with
    /// stale pixels (`State::import_lease`). Until it lands the surface shows its
    /// previous pixels, or black; later commits take the copier path.
    /// `shown_only` leaves hidden surfaces stale; leaving Vulkan for good restores them all.
    fn restore_pixels(&mut self, state: &mut State, shown_only: bool);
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
}
