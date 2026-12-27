//! Renderer selection lives in `wm_gpu::options`; the root shows its notice
//! and trims staging on the renderer's timer.
use crate::state::State;
use stilra_sys::event::Poll;
pub use wm_gpu::options::*;

impl State {
    /// Shows the pending lavapipe notice on the banner (before a frame composes).
    pub(crate) fn show_renderer_notice(&mut self) {
        if take_notice() {
            self.show_notice(LAVAPIPE_NOTICE);
        }
    }

    /// Returns `true` if staging expiry triggered device-loss recovery.
    pub(crate) fn gpu_staging_idle(&mut self, poll: &Poll) -> bool {
        if let Some(gpu) = &mut self.render.gpu
            && let Err(error) = gpu.core.staging.expire(&mut gpu.core.canvas)
            && let Some(gpu) = self.render.gpu.take()
        {
            self.gpu_lost(gpu, error, poll);
            return true;
        }
        false
    }

    /// Composition submit ID for a successful GPU primary present.
    pub fn gpu_profile_submit_id(&self) -> Option<u64> {
        self.render.gpu.as_ref()?.core.profile_submit_id()
    }
}
