use super::{Overlay, Result, Scale, Size};
use crate::RegionBackdrop;
use stilra_ui::{Painter, interact::PointerFeedback};

impl Overlay {
    pub(crate) fn invalidate(&mut self) {
        if let Some(view) = &mut self.view {
            view.invalidate();
        }
    }

    /// Paints the dirty overlay once the compositor has released a slot.
    pub(crate) fn draw(&mut self, paint: impl FnOnce(&mut Painter, Size)) -> Result<()> {
        self.draw_region(None, None, paint)
    }

    pub(super) fn draw_region(
        &mut self,
        bounds: Option<stilra_ui::Rect>,
        pointer: Option<(&PointerFeedback<usize>, u64, bool)>,
        paint: impl FnOnce(&mut Painter, Size),
    ) -> Result<()> {
        let Some(view) = self.view.as_mut().filter(|view| view.pending()) else {
            return Ok(());
        };

        let fallback = self
            .outputs
            .iter()
            .map(|output| output.scale())
            .max()
            .unwrap_or(1);
        view.set_fallback(Scale::from_integer(fallback));
        let scale = view.scale();
        let size = view.size();
        let logical = (size.width as i32, size.height as i32);
        let frost = &self.frost;
        let frost_region = &mut self.frost_region;
        let shapes = &mut self.shapes;
        let queue = &self.queue;
        let root = view.surface().clone();
        let motion = &mut self.pointer_motion;
        let mut request_frame = || {
            if let Some((feedback, now, animating)) = pointer
                && let Some(motion) = motion
            {
                crate::profiling::first_commit();
                motion.present(feedback, now, &root, queue);
                motion.keep(animating, &root, queue);
            }
        };

        if let Some(bounds) = bounds {
            self.canvas_full = None;
            let surface = stilra_ui::Rect::new(0, 0, logical.0, logical.1);
            let bounds = bounds.intersection(surface);
            let backdrop = RegionBackdrop {
                region: bounds,
                color: self.background,
            };

            let (surface, origin) = view.region_surface(backdrop);
            let surface = surface.clone();
            view.paint_region(&self.shm, queue, &mut self.canvas, backdrop, |pixels| {
                request_frame();
                shapes.begin_frost(frost.supported());
                paint(&mut Painter::in_region(pixels, bounds, scale, shapes), size);
                frost.stage(frost_region, &surface, queue, shapes.frost_shapes(), origin);
            })?;
            return Ok(());
        }

        let surface_rect = stilra_ui::Rect::new(0, 0, logical.0, logical.1);
        let pending_damage = view
            .damage()
            .map(|rect| rect.intersection(surface_rect))
            .filter(|rect| !rect.is_empty());
        let surface = view.surface().clone();
        let canvas_full = &mut self.canvas_full;
        view.paint(&self.shm, queue, |physical, memory| {
            request_frame();
            let partial = pending_damage.filter(|_| *canvas_full == Some(physical));
            self.canvas.paint(physical, memory, |pixels| {
                if let Some(clip) = partial {
                    clear_damage_rect(pixels, physical, clip.scaled(scale), self.background);
                    let mut painter = Painter::in_buffer(
                        pixels,
                        logical,
                        (physical.width, physical.height),
                        scale,
                        shapes,
                    )
                    .with_clip(clip);
                    paint(&mut painter, size);
                } else {
                    shapes.begin_frost(frost.supported());
                    pixels.fill(self.background);
                    paint(
                        &mut Painter::in_buffer(
                            pixels,
                            logical,
                            (physical.width, physical.height),
                            scale,
                            shapes,
                        ),
                        size,
                    );
                    frost.stage(frost_region, &surface, queue, shapes.frost_shapes(), (0, 0));
                    *canvas_full = Some(physical);
                }
            });
        })?;

        Ok(())
    }
}

fn clear_damage_rect(pixels: &mut [u32], physical: Size, rect: stilra_ui::Rect, color: u32) {
    let width = physical.width as usize;
    let height = physical.height as usize;
    let x0 = rect.x.max(0) as usize;
    let y0 = rect.y.max(0) as usize;
    let x1 = rect.right().max(0).min(physical.width as i32) as usize;
    let y1 = rect.bottom().max(0).min(physical.height as i32) as usize;
    if x0 >= x1 || y0 >= y1 || width == 0 || height == 0 {
        return;
    }
    for y in y0..y1 {
        let start = y * width + x0;
        let end = y * width + x1;
        if let Some(row) = pixels.get_mut(start..end) {
            row.fill(color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_damage_rect_only_clears_requested_region() {
        let mut pixels = vec![0x11223344; 16];
        clear_damage_rect(
            &mut pixels,
            Size::new(4, 4),
            stilra_ui::Rect::new(1, 1, 2, 2),
            0xAABBCCDD,
        );
        assert_eq!(pixels[0], 0x11223344);
        assert_eq!(pixels[5], 0xAABBCCDD);
        assert_eq!(pixels[6], 0xAABBCCDD);
        assert_eq!(pixels[9], 0xAABBCCDD);
        assert_eq!(pixels[10], 0xAABBCCDD);
        assert_eq!(pixels[15], 0x11223344);
    }
}
