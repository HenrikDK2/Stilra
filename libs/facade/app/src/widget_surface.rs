use std::sync::Arc;

use crate::{
    DamageSurface, Size,
    ui::{Brush, Damage, Painter, Shapes, Text, Theme},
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
        (text, theme, shapes): (&mut Text, &Theme, &mut Shapes),
        mut draw: impl FnMut(&mut Brush),
    ) -> Result<Option<usize>, Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlCallback, FrameTicket>
            + 'static,
    {
        let scale = self.scale();
        self.paint(target, backing, damage, |pixels, clip| {
            pixels.fill(0);
            let mut painter = Painter::in_region(pixels, clip, scale, shapes);
            draw(&mut Brush::new(&mut painter, text, theme));
        })
    }
}
