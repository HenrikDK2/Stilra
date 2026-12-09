use super::*;
use stilra_notifications::Notifications;
use stilra_ui::Theme;

impl State {
    pub fn repaint(&mut self) {
        self.last_tick = monotonic_ns();
        self.bars.invalidate();

        if let Some(view) = &mut self.view {
            view.invalidate();
        }
    }

    /// Bar-only frame: repaint and damage just the bars, skip the paint when no
    /// bar moved a pixel (a callback-only commit keeps the pace), or repaint
    /// everything when a full paint is still due.
    pub(super) fn bar_frame(&mut self, fills: &[Rect], queue: &QueueHandle<Self>, now: u64) {
        let (Some(view), Some(area), false) = (&mut self.view, self.bars.area(), self.bars.full())
        else {
            return self.repaint();
        };

        if self.bars.unchanged(fills) {
            self.clock.request(view.surface(), queue);
            view.surface().commit();
            self.last_frame = now;
        } else {
            view.invalidate_rect(area);
        }

        self.last_tick = now;
    }

    /// Paint a pending frame: bars alone over their backdrops, or everything.
    pub(super) fn draw(
        &mut self,
        history: &Notifications,
        theme: &Theme,
        (queue, now, paced): (&QueueHandle<Self>, u64, bool),
        fills: Vec<Rect>,
    ) -> Result<()> {
        let Some(view) = &mut self.view else {
            return Ok(());
        };

        let surface = view.surface().clone();
        let scale = view.scale();
        let size = view.size();
        let clock = &mut self.clock;
        let requested = &mut self.last_frame;
        let area = Rect::new(0, 0, size.width as i32, size.height as i32);
        let full = self.bars.full();
        let painted = view.paint(&self.shm, queue, |physical, buffer| {
            if paced && clock.ready() {
                clock.request(&surface, queue);
                *requested = now;
            }

            let stride = physical.width as usize;
            self.canvas.paint(physical, buffer, |pixels| {
                if !full && self.bars.restore(pixels, stride) {
                    Widgets::new(&mut self.text, theme, &mut self.shapes).draw(
                        pixels,
                        area,
                        scale,
                        |brush| Stack::paint_timers(brush, &fills),
                    );
                    return;
                }

                self.frost.paint(
                    (&mut self.frost_region, &surface, queue),
                    &mut self.shapes,
                    true,
                    |shapes| {
                        pixels.fill(0);
                        let mut widgets = Widgets::new(&mut self.text, theme, shapes);
                        widgets.draw(pixels, area, scale, |brush| {
                            self.stack.paint(
                                brush,
                                history,
                                &self.pointer,
                                &self.focus,
                                &self.edit,
                            );
                        });
                        self.stack.fade(pixels, stride, scale);
                        self.bars.capture(&self.stack, pixels, stride, scale);
                        widgets.draw(pixels, area, scale, |brush| {
                            Stack::paint_timers(brush, &fills)
                        });
                    },
                );
            });
        })?;

        if painted {
            self.bars.painted(fills);
        }

        Ok(())
    }
}
