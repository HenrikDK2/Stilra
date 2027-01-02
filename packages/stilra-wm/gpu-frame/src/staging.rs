//! Trims staging and idle imports on the renderer's timer.
use crate::dmabuf::retention::ImportsRetention as _;
use crate::lost::GpuLostPeerState;
use stilra_sys::event::Poll;
use wm_state::State;

/// Gpu staging behaviour of the compositor.
pub trait GpuStagingState {
    /// Returns `true` if staging expiry triggered device-loss recovery.
    fn gpu_staging_idle(&mut self, poll: &Poll) -> bool;
}

impl GpuStagingState for State {
    fn gpu_staging_idle(&mut self, poll: &Poll) -> bool {
        let Some(mut gpu) = self.render.gpu.take() else {
            return false;
        };

        let result = gpu.core.staging.expire(&mut gpu.core.canvas, || {
            let now = stilra_sys::time::monotonic_ns();
            let dmabuf_wait = gpu.imports.purge_idle(self, now);
            let shm_wait = crate::shm_holds::purge_idle(&mut gpu.shm_holds, self, now);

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

/// Gpu staging behaviour of a completed frame.
pub trait GpuStagingFrameState {
    /// Arms or updates the idle trim timer once a frame completes with no follow-up damage.
    fn complete_gpu_staging(&mut self, poll: &Poll, follows: bool);
}

impl GpuStagingFrameState for State {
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
            let gpu = self
                .render
                .gpu
                .take()
                .expect("the staging renderer is attached");
            self.gpu_lost(gpu, cause, poll);
        }
    }
}

/// Gpu staging behaviour of the renderer.
pub trait GpuStagingRenderer {
    /// Earliest monotonic deadline when an unheld DMA-BUF or idle SHM import can evict.
    fn idle_import_deadline(&self, state: &State, now: u64) -> Option<u64>;
}

impl GpuStagingRenderer for wm_state::GpuRenderer {
    fn idle_import_deadline(&self, state: &State, now: u64) -> Option<u64> {
        let dmabuf = self.imports.next_idle_deadline(state, now);
        let shm = crate::shm_holds::next_idle_deadline(&self.shm_holds, state);

        match (dmabuf, shm) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}
