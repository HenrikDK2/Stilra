use std::sync::Arc;

use crate::{
    DamageSurface, Size,
    ui::{Brush, Damage, Widgets},
    wl::{
        BufferData, Error, FrameTicket,
        wayland_client::{
            Dispatch, QueueHandle,
            protocol::{
                wl_buffer::WlBuffer, wl_callback::WlCallback, wl_shm::WlShm,
                wl_shm_pool::WlShmPool, wl_surface::WlSurface,
            },
        },
    },
};

impl DamageSurface {
    /// Paint themed widgets into the available dirty bands of a transparent surface.
    pub fn paint_widgets<D>(
        &mut self,
        target: (&WlSurface, Size),
        backing: (&WlShm, &QueueHandle<D>),
        damage: &mut Damage,
        mut widgets: Widgets<'_>,
        mut draw: impl FnMut(&mut Brush),
    ) -> Result<Option<usize>, Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlCallback, FrameTicket>
            + 'static,
    {
        let _paint = stilra_trace::profile::span!("paint");
        let scale = self.scale();
        self.paint(target, backing, damage, |pixels, clip| {
            pixels.fill(0);
            widgets.draw(pixels, clip, scale, &mut draw);
        })
    }
}
