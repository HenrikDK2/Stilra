//! Device-lost fallback: the Vulkan renderer is dropped, rebuilt on lavapipe at once
//! (`fallback.rs`) from the surface pixels, and the GPU comes back after a backoff.
//! The loss mechanics (`Recovery`, the test hook) live in `wm_gpu::lost`.
use crate::dmabuf::stale::ImportsStale as _;
use crate::fallback::GpuFallbackState;
use std::{
    io::{Error, Result},
    os::fd::AsFd,
};
use stilra_sys::event::Poll;
use wm_commit_dmabuf::release::DmabufReleaseStateOps as _;
use wm_commit_pixels::lazy::LazyStateOps as _;
use wm_compose::gpu_targets::GpuTargetState;
pub use wm_gpu::lost::*;
use wm_gpu::options::Selection;
use wm_gpu_paint::callbacks;
use wm_render::animation::hooks::close::HooksCloseState as _;
use wm_render::views::ViewsState as _;
use wm_state::GpuRenderer as Renderer;
use wm_state::State;
use wm_trace_model::Event;

/// Opens the `selection` renderer into `state` and plans its recovery after a
/// loss, if one opened. `scale` divides the retry delay like every product
/// timeout (`WM_TEST_TIME_SCALE`).
pub fn open_into(
    selection: Selection,
    state: &mut State,
    retry: Retry,
    backend: &str,
    size: (i32, i32),
    scale: u32,
) -> Result<()> {
    state.render.gpu = Some(Renderer::new(selection.open(backend, size)?));

    state.render.gpu_recovery = Some(Recovery::new(retry, backend, scale));
    wm_core_api::phase::phase("renderer-open");

    Ok(())
}

/// Bounds recovery to one retry per compose so a failing lavapipe fallback
/// returns the error instead of recursing until stack overflow.
pub fn recover_or_fail<C, T>(
    ctx: &mut C,
    retry: bool,
    cause: Error,
    recover: impl FnOnce(&mut C, Error),
    retry_compose: impl FnOnce(&mut C) -> Result<T>,
) -> Result<T> {
    if !retry {
        let returned = Error::new(cause.kind(), cause.to_string());
        recover(ctx, cause);
        return Err(returned);
    }

    recover(ctx, cause);
    retry_compose(ctx)
}

/// Gpu lost behaviour of the compositor.
pub trait GpuLostPeerState {
    /// Rebuilds on lavapipe after `cause` on `gpu`, which this consumes. Surfaces keep
    /// their pixels; texture-only ones read them back from their last buffer
    /// (`forget_lazy_pixels`), or show nothing until their client repaints. Sampled dma-bufs are
    /// copied back through the copier (until that lands a surface shows its previous
    /// pixels). A copier on the lost device re-advertises linear-only feedback;
    /// late failures from an older device preserve a selected replacement
    /// (`Copier::copy_failed`). The whole output repaints on the next compose.
    fn gpu_lost(&mut self, gpu: Renderer, cause: Error, poll: &Poll);
}

impl GpuLostPeerState for State {
    fn gpu_lost(&mut self, mut gpu: Renderer, cause: Error, poll: &Poll) {
        stilra_log::warn!("renderer", "Vulkan device lost: {cause}");
        let lost_gpu = !gpu.core.lavapipe();
        self.trace
            .push(Event::Number("gpu-device-lost", self.clock.seq));

        if let Some(fence) = gpu.core.pending.take() {
            if let Err(error) = poll.unwatch(fence.as_fd()) {
                stilra_log::debug!("renderer", "gpu: unwatch fence: {error}");
            }

            if !self.clock.fake_kms {
                self.finish_dma_release();
                let output_id = self.arranger.output_id;
                callbacks::retire(self, false, output_id);
            }
        }

        gpu.imports.restore_pixels(self, false);

        self.forget_lazy_pixels();
        self.drop_textured_ghosts();

        // Teardown with the device lost: every Vulkan object frees here.
        drop(gpu);
        self.drop_gpu_targets();
        self.forget_view_images();

        self.dirty.add(self.bounds());

        if !retryable(&cause) {
            // A renderer error that is not device loss (an oversized canvas, say) would
            // fail again on reopen: no retry instead of flapping.
            self.render.gpu_recovery = None;
        }

        if let Some(recovery) = &mut self.render.gpu_recovery
            && let Err(e) = recovery.arm(poll)
        {
            stilra_log::warn!("app", "gpu: retry timer: {e}");
        }

        self.gpu_fallback(lost_gpu);
        if let Err(error) = notify_fixture(b"gpu-device-lost") {
            stilra_log::debug!("renderer", "gpu: notify fixture: {error}");
        }
    }
}

/// Gpu lost behaviour of the compositor.
pub trait GpuLostOwnState {
    /// Retry timer fired: reopens Vulkan and repaints on it, or backs off again.
    fn gpu_retry(&mut self, poll: &Poll) -> Result<()>;
    fn gpu_retry_step(&mut self, recovery: &mut Recovery, poll: &Poll) -> Result<()>;
}

impl GpuLostOwnState for State {
    fn gpu_retry(&mut self, poll: &Poll) -> Result<()> {
        let Some(mut recovery) = self.render.gpu_recovery.take() else {
            return Ok(());
        };

        // Restored whatever happens, or Vulkan would never be retried.
        let result = self.gpu_retry_step(&mut recovery, poll);
        self.render.gpu_recovery = Some(recovery);

        result
    }

    fn gpu_retry_step(&mut self, recovery: &mut Recovery, poll: &Poll) -> Result<()> {
        let Some(backend) = recovery.due()? else {
            return Ok(());
        };

        match Selection::open_vulkan(backend, (self.w, self.h)) {
            Ok(renderer) => {
                stilra_log::info!("app", "gpu: Vulkan restored");
                self.trace
                    .push(Event::Number("gpu-restored", self.clock.seq));
                recovery.fallback = false;
                self.gpu_replace(Renderer::new(renderer), poll);
                if let Err(error) = notify_fixture(b"gpu-restored") {
                    stilra_log::debug!("renderer", "gpu: notify fixture: {error}");
                }
            }
            Err(e) => {
                stilra_log::warn!("app", "gpu: Vulkan retry failed: {e}");
                recovery.arm(poll)?;
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests;
