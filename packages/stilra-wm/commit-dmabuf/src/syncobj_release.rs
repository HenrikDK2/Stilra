//! Release points of explicit sync commits, signaled once wm stops using the buffer.
use wm_state::State;

/// `State` operations of this module.
pub trait SyncobjReleaseStateOps {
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

        let mut surface_holds = crate::held::SurfaceHolds::new(&self.surfaces);

        self.sync.release.signal_points(&mut surface_holds);
    }
}
