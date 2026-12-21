//! Lavapipe stands in for a lost GPU: the renderer is rebuilt on it at once, so Vulkan
//! composes every frame while the GPU backs off, and the retry hands over to the GPU.
//! Surface pixels are read back on a healthy device or restored after a failure.
use super::{Renderer, callbacks, lost::Recovery, options};
use crate::{state::State, trace::Event};
use std::os::fd::AsFd;
use stilra_sys::event::Poll;

#[cfg(feature = "unit-tests")]
#[path = "fallback/tests.rs"]
mod tests;

/// Keep the old renderer alive through DMA restoration and lost-pixel recovery.
fn prepare_pixels(state: &mut State, completed: bool, prepare: impl FnOnce(&mut State, bool)) {
    prepare(state, completed);

    if !completed {
        state.forget_lazy_pixels();
    }
}

impl State {
    /// Rebuilds the renderer on lavapipe after a loss (a fresh lavapipe device when the
    /// fallback itself was lost). A lavapipe that fails to open ends the session: there
    /// is no other way to compose. A lost GPU raises the session's lavapipe notice.
    pub(super) fn gpu_fallback(&mut self, lost_gpu: bool) {
        match options::Selection::open_node(0, "recovery", (self.w, self.h)) {
            Ok(renderer) => {
                stilra_log::warn!(
                    "renderer",
                    renderer = "lavapipe",
                    "Vulkan rebuilt on lavapipe until the GPU returns"
                );
                self.trace.push(Event::Number("gpu-fallback", self.seq));
                self.render.gpu = Some(Renderer::new(renderer));
                self.render.copier.reset();
                self.render.copier.prepare(self.render.gpu.as_ref());
                self.recover_dma_placeholders();
                self.render
                    .gpu_recovery
                    .get_or_insert_with(Recovery::none)
                    .fallback = true;

                if lost_gpu {
                    options::notice_lavapipe();
                }
            }
            Err(error) => {
                let error = options::no_renderer(error);
                stilra_log::fatal(&error);
                panic!("{error}");
            }
        }
    }

    /// Retires the renderer for `next` after recovering surface pixels. A failed
    /// completion restores lost textures from their source or requests a repaint.
    pub(super) fn gpu_replace(&mut self, next: Renderer, poll: &Poll) {
        if let Some(mut old) = self.render.gpu.take() {
            let completed = old.core.canvas.completed().is_ok();

            if let Some(fence) = old.core.pending.take() {
                let _ = poll.unwatch(fence.as_fd());

                if !self.fake_kms_clock {
                    self.finish_dma_release();
                    callbacks::retire(self, completed);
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
        }

        self.render.gpu = Some(next);
        self.render.copier.replace(self.render.gpu.as_ref());
        self.recover_dma_placeholders();
        self.dirty.add(self.bounds());
    }
}
