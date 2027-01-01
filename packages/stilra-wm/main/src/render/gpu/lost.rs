//! Device-lost fallback: the Vulkan renderer is dropped, rebuilt on lavapipe at once
//! (`fallback.rs`) from the surface pixels, and the GPU comes back after a backoff.
//! The loss mechanics (`Recovery`, the test hook) live in `wm_gpu::lost`.
use super::{callbacks, options::Selection};
use crate::render::gpu::GpuModState as _;
use crate::render::gpu::dmabuf::ImportsStale as _;
use crate::render::gpu::fallback::GpuFallbackState;
use crate::render::gpu::options::GpuOptionsCrateState;
use crate::render::gpu::targets::GpuTargetState;
use crate::{
    commit::{dmabuf::release::DmabufReleaseStateOps as _, lazy::LazyStateOps as _},
    render::{
        animation::hooks::close::HooksCloseState as _, gpu::capture::CaptureStateOps as _,
        views::ViewsState as _,
    },
    state::State,
    trace::Event,
};
use std::{
    io::{Error, Result},
    os::fd::AsFd,
};
use stilra_sys::event::Poll;
pub use wm_gpu::lost::*;
use wm_state::GpuRenderer as Renderer;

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
    crate::diagnostics::phase("renderer-open");

    Ok(())
}

/// Bounds recovery to one retry per compose so a failing lavapipe fallback
/// returns the error instead of recursing until stack overflow.
pub(super) fn recover_or_fail<C, T>(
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
pub(crate) trait GpuLostPeerState {
    /// Rebuilds on lavapipe after `cause` on `gpu`, which this consumes. Surfaces keep
    /// their pixels; texture-only ones read them back from their last buffer
    /// (`forget_lazy_pixels`), or show nothing until their client repaints. Sampled dma-bufs are
    /// copied back through the copier (until that lands a surface shows its previous
    /// pixels). A copier on the lost device re-advertises linear-only feedback;
    /// late failures from an older device preserve a selected replacement
    /// (`Copier::copy_failed`). The whole output repaints on the next compose.
    fn gpu_lost(&mut self, gpu: Renderer, cause: Error, poll: &Poll);
    /// `gpu_lost`, then the frame that was owed, drawn at once on the fallback.
    fn gpu_lost_compose(
        &mut self,
        gpu: Renderer,
        cause: Error,
        poll: &Poll,
        retry: bool,
    ) -> Result<()>;
}

impl GpuLostPeerState for State {
    fn gpu_lost(&mut self, mut gpu: Renderer, cause: Error, poll: &Poll) {
        stilra_log::warn!("renderer", "Vulkan device lost: {cause}");
        let lost_gpu = !gpu.core.lavapipe();
        self.trace
            .push(Event::Number("gpu-device-lost", self.clock.seq));

        if let Some(fence) = gpu.core.pending.take() {
            let _ = poll.unwatch(fence.as_fd());

            if !self.clock.fake_kms {
                self.finish_dma_release();
                callbacks::retire(self, false);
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
        let _ = notify_fixture(b"gpu-device-lost");
    }

    fn gpu_lost_compose(
        &mut self,
        gpu: Renderer,
        cause: Error,
        poll: &Poll,
        retry: bool,
    ) -> Result<()> {
        self.dirty.add(self.bounds());
        recover_or_fail(
            self,
            retry,
            cause,
            |state, cause| state.gpu_lost(gpu, cause, poll),
            |state| state.headless_compose_inner(poll, false),
        )
    }
}

/// Gpu lost behaviour of the compositor.
pub trait GpuLostState {
    /// Handles a poll wakeup of the renderer: a frame fence or the retry timer.
    fn gpu_wake(&mut self, token: u64, poll: &Poll, refresh: u32) -> Result<()>;
}

impl GpuLostState for State {
    fn gpu_wake(&mut self, token: u64, poll: &Poll, refresh: u32) -> Result<()> {
        match token {
            RETRY => self.gpu_retry(poll),
            wm_gpu::staging::STAGING_IDLE => {
                self.gpu_staging_idle(poll);
                Ok(())
            }
            super::capture::CAPTURE => {
                self.gpu_capture_wake(poll, Self::gpu_lost);
                Ok(())
            }
            _ => self.gpu_complete(poll, refresh),
        }
    }
}

/// Gpu lost behaviour of the compositor.
trait GpuLostOwnState {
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
                let _ = notify_fixture(b"gpu-restored");
            }
            Err(e) => {
                stilra_log::warn!("app", "gpu: Vulkan retry failed: {e}");
                recovery.arm(poll)?;
            }
        }

        Ok(())
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
