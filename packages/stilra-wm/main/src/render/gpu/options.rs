//! Renderer selection lives in `wm_gpu::options`; the root shows its notice
//! and trims staging on the renderer's timer.
use crate::render::gpu::dmabuf::ImportsRetention as _;
use crate::render::gpu::lost::GpuLostPeerState;
use crate::state::State;
use stilra_sys::event::Poll;
pub use wm_gpu::options::*;
use wm_ops_base::session::notice::SessionNoticeState as _;

/// Gpu options behaviour of the compositor.
pub(crate) trait GpuOptionsCrateState {
    /// Shows the pending lavapipe notice on the banner (before a frame composes).
    fn show_renderer_notice(&mut self);
    /// Returns `true` if staging expiry triggered device-loss recovery.
    fn gpu_staging_idle(&mut self, poll: &Poll) -> bool;
}

impl GpuOptionsCrateState for State {
    fn show_renderer_notice(&mut self) {
        if take_notice() {
            self.show_notice(LAVAPIPE_NOTICE);
        }
    }

    fn gpu_staging_idle(&mut self, poll: &Poll) -> bool {
        let Some(mut gpu) = self.render.gpu.take() else {
            return false;
        };

        let result = gpu.core.staging.expire(&mut gpu.core.canvas, || {
            let now = stilra_sys::time::monotonic_ns();
            let dmabuf_wait = gpu.imports.purge_idle(self, now);
            let shm_wait = super::shm_holds::purge_idle(&mut gpu.shm_holds, self, now);

            match (dmabuf_wait, shm_wait) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
        });

        match result {
            Ok(()) => {
                self.render.gpu = Some(gpu);
                false
            }
            Err(error) => {
                self.gpu_lost(gpu, error, poll);
                true
            }
        }
    }
}

/// Gpu options behaviour of the compositor.
pub(super) trait GpuOptionsPeerState {
    /// Arms or updates the idle trim timer once a frame completes with no follow-up damage.
    fn complete_gpu_staging(&mut self, poll: &Poll, follows: bool);
}

impl GpuOptionsPeerState for State {
    fn complete_gpu_staging(&mut self, poll: &Poll, follows: bool) {
        let extra = (!follows)
            .then(|| {
                self.render.gpu.as_ref().and_then(|gpu| {
                    gpu.idle_import_deadline(self, stilra_sys::time::monotonic_ns())
                })
            })
            .flatten();
        let Some(gpu) = &mut self.render.gpu else {
            return;
        };

        if let Err(cause) = gpu
            .core
            .staging
            .completed(poll, follows, &gpu.core.canvas, extra)
        {
            let gpu = self.render.gpu.take().unwrap();
            self.gpu_lost(gpu, cause, poll);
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

/// Gpu options behaviour of the renderer.
pub(crate) trait GpuOptionsRenderer {
    /// Earliest monotonic deadline when an unheld DMA-BUF or idle SHM import can evict.
    fn idle_import_deadline(&self, state: &State, now: u64) -> Option<u64>;
}

impl GpuOptionsRenderer for wm_state::GpuRenderer {
    fn idle_import_deadline(&self, state: &State, now: u64) -> Option<u64> {
        let dmabuf = self.imports.next_idle_deadline(state, now);
        let shm = super::shm_holds::next_idle_deadline(&self.shm_holds, state);

        match (dmabuf, shm) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}
