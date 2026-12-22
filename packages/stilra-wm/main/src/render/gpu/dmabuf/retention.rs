//! Dead protocol buffers may still carry a current, pending or queued image.
use super::{Imports, Surface, WlBuffer};
use crate::state::State;
use wayland_server::Resource;

#[cfg(feature = "unit-tests")]
mod tests;

fn held(surfaces: &[Surface], buffer: &WlBuffer) -> bool {
    surfaces.iter().any(|surface| {
        surface.staged.buffer.as_set() == Some(buffer)
            || surface.dma.holds(buffer)
            || surface.sub.as_ref().is_some_and(|sub| sub.caches(buffer))
    })
}

impl Imports {
    /// Keep client swapchain imports while live, or while any attachment needs them.
    /// Submitted frames own a separate reference until device-confirmed completion.
    pub(in crate::render::gpu) fn purge(&mut self, surfaces: &[Surface]) {
        self.buffers
            .retain(|buffer, _| buffer.is_alive() || held(surfaces, buffer));
        self.destroyed
            .retain(|buffer| self.buffers.contains_key(buffer));
    }

    pub(super) fn destroyed(&mut self, buffer: &WlBuffer) {
        if self.buffers.contains_key(buffer) && !self.destroyed.contains(buffer) {
            self.destroyed.push(buffer.clone());
        }
    }

    /// Event cleanup visits only dead imports that could not be freed at destruction.
    fn reap_destroyed(&mut self, surfaces: &[Surface]) {
        self.destroyed.retain(|buffer| {
            if held(surfaces, buffer) {
                true
            } else {
                self.buffers.remove(buffer);
                false
            }
        });
    }
}

impl State {
    pub(crate) fn forget_dmabuf_import(&mut self, buffer: &WlBuffer) {
        if let Some(gpu) = &mut self.render.gpu {
            gpu.imports.destroyed(buffer);
            gpu.imports.reap_destroyed(&self.surfaces);
        }
    }

    pub(crate) fn reap_dmabuf_imports(&mut self) {
        if let Some(gpu) = &mut self.render.gpu {
            gpu.imports.reap_destroyed(&self.surfaces);
        }
    }
}
