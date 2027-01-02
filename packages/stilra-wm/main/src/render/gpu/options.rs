//! Renderer selection lives in `wm_gpu::options`; the root shows its notice.
use crate::state::State;
pub use wm_gpu::options::*;
use wm_ops_base::session::notice::SessionNoticeState as _;

/// Gpu options behaviour of the compositor.
pub(crate) trait GpuOptionsCrateState {
    /// Shows the pending lavapipe notice on the banner (before a frame composes).
    fn show_renderer_notice(&mut self);
}

impl GpuOptionsCrateState for State {
    fn show_renderer_notice(&mut self) {
        if take_notice() {
            self.show_notice(LAVAPIPE_NOTICE);
        }
    }
}

/// Gpu options behaviour of the compositor.
pub trait GpuOptionsState {
    /// Composition submit ID for a successful GPU primary present.
    fn gpu_profile_submit_id(&self) -> Option<u64>;
}

impl GpuOptionsState for State {
    #[inline]
    fn gpu_profile_submit_id(&self) -> Option<u64> {
        self.render.gpu.as_ref()?.core.profile_submit_id()
    }
}
