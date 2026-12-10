//! Lavapipe stands in for a lost GPU: the renderer is rebuilt on it at once, so Vulkan
//! composes every frame while the GPU backs off, and the retry hands over to the GPU
//! again without asking clients to repaint.
use super::{Renderer, callbacks, lost::Recovery, options};
use crate::{state::State, trace::Event};
use std::os::fd::AsFd;
use stilra_sys::event::Poll;

impl Renderer {
    /// Composes on lavapipe (Vulkan on the CPU), not a GPU.
    pub(crate) fn lavapipe(&self) -> bool {
        let name = self.device().name().to_ascii_lowercase();

        name.contains("llvmpipe") || name.contains("lavapipe")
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
                self.render.gpu = Some(renderer);
                self.render.copier.reset();
                self.render.copier.prepare(self.render.gpu.as_ref());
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

    /// Retires the healthy renderer (the lavapipe fallback) for `next`: surfaces take
    /// their pixels back from it first, so `next` uploads them and no client repaints.
    pub(super) fn gpu_replace(&mut self, next: Renderer, poll: &Poll) {
        if let Some(mut old) = self.render.gpu.take() {
            let _ = old.canvas.completed();

            if let Some(fence) = old.pending.take() {
                let _ = poll.unwatch(fence.as_fd());

                if !self.fake_kms_clock {
                    self.finish_dma_release();
                    callbacks::complete(self, None);

                    for surface in &mut self.surfaces {
                        surface.completed_callbacks = 0;
                    }
                }
            }

            old.materialize_all(self);
            old.imports.restore_pixels(self, false);
            drop(old);
            self.drop_gpu_targets();
        }

        self.render.gpu = Some(next);
        self.render.copier.reset();
        self.render.copier.prepare(self.render.gpu.as_ref());
        self.dirty.add(self.bounds());
    }
}
