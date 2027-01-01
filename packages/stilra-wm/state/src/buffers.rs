//! Client buffers that die: their renderer imports are dropped. The `wl_buffer` data is read far
//! below the behaviour crates, so its dispatch lives with [`State`].

use crate::{State, Surface};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource,
    backend::{ClientId, ObjectId},
    protocol::wl_buffer::{self, WlBuffer},
};
use wm_buffer::{SolidPixel, dmabuf::Image, shm::Buffer};
use wm_gpu_model::dmabuf::Imports;

/// Whether any surface still references `buffer` in a current, staged, queued, or cached slot.
pub fn attached(surfaces: &[Surface], buffer: &WlBuffer) -> bool {
    surfaces.iter().any(|surface| {
        surface.staged.buffer.as_set() == Some(buffer)
            || surface.dma.holds(buffer)
            || surface.sub.as_ref().is_some_and(|sub| sub.caches(buffer))
    })
}

/// Imports of destroyed dma-bufs.
pub trait ImportsDestroy {
    fn destroyed(&mut self, buffer: &WlBuffer);
    /// Event cleanup visits only dead imports that could not be freed at destruction.
    fn reap_destroyed(&mut self, surfaces: &[Surface]);
}

impl ImportsDestroy for Imports {
    fn destroyed(&mut self, buffer: &WlBuffer) {
        if self.buffers.contains_key(buffer) && !self.retention.destroyed.contains(buffer) {
            self.retention.destroyed.push(buffer.clone());
        }
    }

    fn reap_destroyed(&mut self, surfaces: &[Surface]) {
        self.retention.destroyed.retain(|buffer| {
            if attached(surfaces, buffer) {
                true
            } else {
                self.buffers.remove(buffer);
                self.retention.last_used.remove(buffer);
                false
            }
        });
    }
}

/// The renderer's imports of client buffers.
pub trait BufferImports {
    /// A shm `wl_buffer` was destroyed.
    fn forget_shm_import(&mut self, buffer: &ObjectId);
    fn forget_dmabuf_import(&mut self, buffer: &WlBuffer);
    fn reap_dmabuf_imports(&mut self);
}

impl BufferImports for State {
    fn forget_shm_import(&mut self, buffer: &ObjectId) {
        if let Some(gpu) = &mut self.render.gpu {
            gpu.shm_holds.forget_buffer(&mut gpu.core.canvas, buffer);
            gpu.shm_holds.sync_timer();
        }
    }

    fn forget_dmabuf_import(&mut self, buffer: &WlBuffer) {
        if let Some(gpu) = &mut self.render.gpu {
            gpu.imports.destroyed(buffer);
            gpu.imports.reap_destroyed(&self.surfaces);
        }
    }

    fn reap_dmabuf_imports(&mut self) {
        if let Some(gpu) = &mut self.render.gpu {
            gpu.imports.reap_destroyed(&self.surfaces);
        }
    }
}

impl Dispatch<WlBuffer, Buffer> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlBuffer,
        _: wl_buffer::Request,
        _: &Buffer,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(state: &mut Self, _: ClientId, resource: &WlBuffer, buffer: &Buffer) {
        state.forget_shm_import(&resource.id());
        state.shm.retirement.stage(buffer);
    }
}

impl Dispatch<WlBuffer, Image> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlBuffer,
        _: wl_buffer::Request,
        _: &Image,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(state: &mut Self, _: ClientId, buffer: &WlBuffer, _: &Image) {
        state.forget_dmabuf_import(buffer);
    }
}

impl Dispatch<WlBuffer, SolidPixel> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlBuffer,
        _: wl_buffer::Request,
        _: &SolidPixel,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}
