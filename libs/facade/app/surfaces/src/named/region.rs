use crate::PixelCanvas;

use super::{
    Arc, BufferData, Dispatch, Error, FrameTicket, NamedView, QueueHandle, RegionBackdrop, Shown,
    WlBuffer, WlCallback, WlShm, WlShmPool, WlSurface,
};

impl<K: Copy + Send + Sync + 'static> NamedView<K> {
    pub fn region_surface(&self, backdrop: RegionBackdrop) -> (&WlSurface, (i32, i32)) {
        if let Some(solid) = self
            .solid
            .as_ref()
            .filter(|solid| solid.supports(self.logical, self.scale(), backdrop))
        {
            return (
                solid.content_surface(),
                (backdrop.region.x, backdrop.region.y),
            );
        }

        (self.surface(), (0, 0))
    }

    /// Paint a logical region over a uniform premultiplied backdrop.
    /// A slot with the same region and backdrop only needs its content rewritten.
    ///
    /// ```ignore
    /// let backdrop = RegionBackdrop { region: bounds, color: 0x66000000 };
    /// view.paint_region(shm, queue, &mut canvas, backdrop, |pixels| {
    ///     pixels.fill(0xffffffff);
    /// })?;
    /// ```
    pub fn paint_region<D>(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<D>,
        canvas: &mut PixelCanvas,
        mut backdrop: RegionBackdrop,
        draw: impl FnOnce(&mut [u32]),
    ) -> Result<bool, Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlCallback, FrameTicket>
            + 'static,
    {
        if !self.pending() {
            return Ok(false);
        }

        let scale = self.scale();

        if let Some(solid) = self
            .solid
            .as_mut()
            .filter(|solid| solid.supports(self.logical, scale, backdrop))
        {
            let paint = crate::solid_overlay::SolidPaint {
                logical: self.logical,
                region: backdrop.region,
                damage: self.damage,
                scale,
            };

            if !solid.paint(paint, shm, queue, |size, memory| {
                canvas.fill_region(size.area(), backdrop.color);
                draw(&mut canvas.0);
                memory.copy_pixels(0, &canvas.0);
            })? {
                return Ok(false);
            }

            let surface = self.role.surface();
            crate::profiling::first_commit();
            solid.commit(surface, self.logical, backdrop.region, || {
                if let Some(scale) = self.target.surface_scale_mut() {
                    scale.place(surface, self.logical);
                }
            });
            self.dirty = false;
            self.damage = None;
            return Ok(true);
        }

        backdrop.region = backdrop.region.scaled(scale);
        self.paint_slot(shm, queue, |size, memory, shown| {
            let fill_surroundings = shown.backdrop != Some(backdrop);
            canvas.write_region(size, memory, backdrop, fill_surroundings, draw);
            *shown = Shown {
                backdrop: Some(backdrop),
                stale: None,
            };
        })
    }
}
