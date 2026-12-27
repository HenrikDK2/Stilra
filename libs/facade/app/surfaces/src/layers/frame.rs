use std::sync::Arc;

use super::ViewFrame;
use crate::{OutputMemory, wl::*};
use wayland_client::{
    Dispatch, QueueHandle,
    protocol::{
        wl_buffer::WlBuffer, wl_callback::WlCallback, wl_shm_pool::WlShmPool, wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1;

impl<D, H: Default> ViewFrame<'_, D, H>
where
    D: Dispatch<WlBuffer, Arc<BufferData>>
        + Dispatch<WlShmPool, ()>
        + Dispatch<WlCallback, FrameTicket>
        + 'static,
{
    /// Configured surface extent in logical coordinates.
    pub fn logical_size(&self) -> Size {
        self.logical
    }

    /// Effective scale used to compute this frame's buffer dimensions.
    pub fn scale(&self) -> Scale {
        self.target.scale()
    }

    /// Buffer extent in physical pixels.
    pub fn size(&self) -> Size {
        self.target.physical(self.logical)
    }

    /// Present one frame. Return damage and whether the animation needs another frame.
    pub fn paint(
        &mut self,
        draw: impl FnOnce(&mut OutputMemory, &mut H) -> (SurfaceDamage, bool),
        before_commit: impl FnOnce(&WlSurface),
    ) -> Result<bool, Error> {
        self.paint_frame(
            |slot| {
                let (pixels, history) = slot.pixels();
                draw(pixels, history)
            },
            before_commit,
        )
    }

    /// Access all slot histories before drawing into the acquired slot.
    pub fn paint_frame(
        &mut self,
        draw: impl FnOnce(&mut BufferedFrame<'_, H, D>) -> (SurfaceDamage, bool),
        before_commit: impl FnOnce(&WlSurface),
    ) -> Result<bool, Error> {
        if !self.target.ready() {
            return Ok(false);
        }

        let Some(mut slot) =
            self.target
                .acquire(self.layer.surface(), self.logical, self.shm, self.queue)?
        else {
            return Ok(false);
        };
        let (damage, animated) = draw(&mut slot);
        crate::profiling::first_commit();
        slot.present_with(damage, animated, before_commit);
        Ok(true)
    }

    /// Whether this frame can stretch a single-pixel buffer over the layer.
    pub fn has_viewport(&self) -> bool {
        self.has_viewport
    }

    /// Present an opaque RGB fill using the layer's existing viewport. If
    /// unavailable, return false so the caller can paint its usual SHM frame.
    pub fn present_solid(
        &mut self,
        manager: &WpSinglePixelBufferManagerV1,
        rgb: u32,
        before_commit: impl FnOnce(&WlSurface),
    ) -> bool
    where
        D: Dispatch<WlBuffer, ()>,
    {
        if !self.has_viewport || !self.target.ready() {
            return false;
        }
        let Some(scale) = self.target.surface_scale_mut() else {
            return false;
        };
        let surface = self.layer.surface();
        let buffer = pixel_buffer(manager, rgb | 0xff00_0000, self.queue);
        scale.place(surface, self.logical);
        surface.attach(Some(&buffer), 0, 0);
        surface.damage(0, 0, i32::MAX, i32::MAX);
        before_commit(surface);
        crate::profiling::first_commit();
        surface.commit();
        buffer.destroy();
        true
    }

    pub fn free_memory(&mut self) {
        self.target.free_memory();
    }

    /// Release spare compositor-released SHM slots for this output, keeping at most one.
    pub fn trim_released(&mut self) {
        self.target.trim_released();
    }
}

pub(crate) fn pixel_buffer<D: Dispatch<WlBuffer, ()> + 'static>(
    manager: &WpSinglePixelBufferManagerV1,
    color: u32,
    queue: &QueueHandle<D>,
) -> WlBuffer {
    let [alpha, red, green, blue] = color
        .to_be_bytes()
        .map(|value| u32::from(value) * 0x0101_0101);

    manager.create_u32_rgba_buffer(red, green, blue, alpha, queue, ())
}
