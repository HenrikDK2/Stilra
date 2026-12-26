use super::{Overlay, Result, Scale, Size};
use crate::RegionBackdrop;
use stilra_app_surfaces::Band;
use stilra_ui::{Painter, interact::PointerFeedback};

impl Overlay {
    pub(crate) fn invalidate(&mut self) {
        if let Some(view) = &mut self.view {
            view.invalidate();
        }
    }

    /// Paints the dirty overlay once the compositor has released a slot.
    pub(crate) fn draw(&mut self, paint: impl FnMut(&mut Painter, Size)) -> Result<()> {
        self.draw_region(None, None, paint)
    }

    pub(super) fn draw_region(
        &mut self,
        bounds: Option<stilra_ui::Rect>,
        pointer: Option<(&PointerFeedback<usize>, u64, bool)>,
        mut paint: impl FnMut(&mut Painter, Size),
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

        let partial = view.damage().is_some();
        let surface = view.surface().clone();
        view.paint_bands(&self.shm, queue, |memory, physical, bands| {
            request_frame();
            if !partial {
                shapes.begin_frost(frost.supported());
            }
            for Band {
                logical,
                physical: area,
            } in bands
            {
                self.canvas
                    .paint_band((area, physical.width as usize), memory, |pixels| {
                        pixels.fill(self.background);
                        paint(
                            &mut Painter::in_band(pixels, (logical, area), scale, shapes),
                            size,
                        );
                    });
            }
            if !partial {
                frost.stage(frost_region, &surface, queue, shapes.frost_shapes(), (0, 0));
            }
        })?;

        Ok(())
    }
}
