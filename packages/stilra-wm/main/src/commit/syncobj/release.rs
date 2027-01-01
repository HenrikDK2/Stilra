//! Release points of explicit sync commits, signaled once wm stops using the buffer.
use crate::state::State;

#[cfg(feature = "unit-tests")]
use {
    super::Point,
    std::sync::Arc,
    stilra_sys_display::drm::syncobj::Timeline,
    wayland_server::{Resource, protocol::wl_buffer::WlBuffer},
    wm_buffer::dmabuf::Image,
    wm_commit_model::syncobj::{MAX_RELEASE_POINTS_PER_CLIENT, MAX_TIMELINES_PER_CLIENT},
};

/// `State` operations of this module.
pub(crate) trait SyncobjReleaseStateOps {
    /// Signals the release point of every buffer that is no longer shown, queued,
    /// cached by a subsurface, read by a copy or waiting for a frame to retire it.
    /// Runs where wl_buffer.release is sent (`State::finish_dma_release`).
    fn signal_release_points(&mut self);
}

impl SyncobjReleaseStateOps for State {
    fn signal_release_points(&mut self) {
        if self.sync.release.syncobj.points.is_empty() {
            return;
        }

        let mut surface_holds = crate::commit::dmabuf::held::SurfaceHolds::new(&self.surfaces);

        self.sync.release.signal_points(&mut surface_holds);
    }
}

#[cfg(feature = "unit-tests")]
pub(super) mod bounds_tests;
#[cfg(feature = "unit-tests")]
mod tests;
