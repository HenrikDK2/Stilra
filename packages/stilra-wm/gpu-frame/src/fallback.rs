//! Lavapipe stands in for a lost GPU: the renderer is rebuilt on it at once, so Vulkan
//! composes every frame while the GPU backs off, and the retry hands over to the GPU.
//! Surface pixels are read back on a healthy device or restored after a failure.
use crate::dmabuf::stale::ImportsStale as _;
use crate::options;
use std::os::fd::AsFd;
use stilra_sys::event::Poll;
use wm_commit_dmabuf::release::DmabufReleaseStateOps as _;
use wm_commit_pixels::dmabuf::lease::recovery::DmabufLeaseRecoveryStateOps as _;
use wm_commit_pixels::lazy::LazyStateOps as _;
use wm_compose::gpu_targets::GpuTargetState;
use wm_gpu::lost::Recovery;
use wm_gpu_paint::callbacks;
use wm_gpu_scene::lazy::GpuLazyPeerRenderer;
use wm_render::animation::hooks::close::HooksCloseState as _;
use wm_render::views::ViewsState as _;
use wm_state::GpuRenderer as Renderer;
use wm_state::State;
use wm_trace_model::Event;

/// Keep the old renderer alive through DMA restoration and lost-pixel recovery.
pub fn prepare_pixels(state: &mut State, completed: bool, prepare: impl FnOnce(&mut State, bool)) {
    prepare(state, completed);

    if !completed {
        state.forget_lazy_pixels();
    }
}

/// Gpu fallback behaviour of the compositor.
pub trait GpuFallbackState {
    /// Rebuilds the renderer on lavapipe after a loss (a fresh lavapipe device when the
    /// fallback itself was lost), or on the GPU at once where lavapipe is not installed. The
    /// session ends when neither opens: there is no other way to compose. A lost GPU raises
    /// the session's lavapipe notice.
    fn gpu_fallback(&mut self, lost_gpu: bool);
    /// Retires the renderer for `next` after recovering surface pixels. A failed
    /// completion restores lost textures from their source or requests a repaint.
    fn gpu_replace(&mut self, next: Renderer, poll: &Poll);
}

impl GpuFallbackState for State {
    fn gpu_fallback(&mut self, lost_gpu: bool) {
        let (renderer, software) = match options::Selection::open_fallback((self.w, self.h)) {
            Ok(renderer) => (renderer, true),
            Err(error) => match self.gpu_reopen() {
                Some(renderer) => (renderer, false),
                None => {
                    let error = options::no_renderer(error);
                    stilra_log::fatal(&error);
                    panic!("{error}");
                }
            },
        };

        if software {
            stilra_log::warn!(
                "renderer",
                renderer = "lavapipe",
                "Vulkan rebuilt on lavapipe until the GPU returns"
            );
            self.trace
                .push(Event::Number("gpu-fallback", self.clock.seq));
        } else {
            stilra_log::warn!("renderer", "no lavapipe to stand in; the GPU opened again");
            self.trace
                .push(Event::Number("gpu-restored", self.clock.seq));
        }

        self.render.gpu = Some(Renderer::new(renderer));
        self.render.copier.reset();
        self.render
            .copier
            .prepare(wm_commit_intake::sampled::device(&self.render.gpu));
        self.recover_dma_placeholders();
        self.render
            .gpu_recovery
            .get_or_insert_with(Recovery::none)
            .fallback = software;

        if lost_gpu && software {
            options::notice_lavapipe();
        }
    }

    fn gpu_replace(&mut self, next: Renderer, poll: &Poll) {
        if let Some(mut old) = self.render.gpu.take() {
            let completed = old.core.canvas.completed().is_ok();

            if let Some(fence) = old.core.pending.take() {
                if let Err(error) = poll.unwatch(fence.as_fd()) {
                    stilra_log::debug!("renderer", "gpu: unwatch fence: {error}");
                }

                if !self.clock.fake_kms {
                    self.finish_dma_release();
                    let output_id = self.arranger.output_id;
                    callbacks::retire(self, completed, output_id);
                }
            }

            prepare_pixels(self, completed, |state, can_readback| {
                if can_readback {
                    old.materialize_all(state);
                }

                old.imports.restore_pixels(state, false);
            });
            drop(old);
            self.drop_textured_ghosts();
            self.drop_gpu_targets();
            self.forget_view_images();
        }

        self.render.gpu = Some(next);
        self.render
            .copier
            .replace(wm_commit_intake::sampled::device(&self.render.gpu));
        self.recover_dma_placeholders();
        self.dirty.add(self.bounds());
    }
}

/// Gpu fallback behaviour of the compositor.
trait GpuFallbackOwnState {
    /// Opens the GPU again right after its loss, as often as retries are left.
    fn gpu_reopen(&mut self) -> Option<wm_gpu::Renderer<stilra_sys_vulkan_canvas::Canvas>>;
}

impl GpuFallbackOwnState for State {
    fn gpu_reopen(&mut self) -> Option<wm_gpu::Renderer<stilra_sys_vulkan_canvas::Canvas>> {
        let backend = self.render.gpu_recovery.as_mut()?.now()?;

        options::Selection::open_vulkan(backend, (self.w, self.h))
            .inspect_err(|error| stilra_log::warn!("renderer", "GPU not reopened: {error}"))
            .ok()
    }
}
