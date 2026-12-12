use super::*;
use crate::{Result, State};
use stilra_app::ViewFrame;
use stilra_wlclient::{BufferedFrame, SurfaceDamage};
use wayland_client::QueueHandle;

impl Screen {
    fn prepare_rail(
        &mut self,
        content: &mut Content,
        desktop: &crate::desktop::Desktop,
        len: usize,
    ) {
        if self.rail.is_none() {
            let rail = content.rail(self.logical.1 as i32, desktop);
            self.tiles = crate::drawer::Tiles::from_services(
                &content.services,
                &crate::providers::Status::indicators(&content.services),
            );
            self.dirty = vec![false; rail.widgets.len() + 4 + crate::drawer::CONTROLS.len()];
            self.dirty[0] = true;
            self.rail = Some(rail);
            self.layout_tray(content);
            self.reflow =
                super::reflow::repaint(self.logical.0 as i32, self.logical.1 as i32, self.scale);
            self.apply_live();
            self.pixels.resize(len, 0);
        }
    }

    /// Repaints the rail clock when the calendar popup opens or closes.
    fn sync_clock_tint(&mut self) {
        let open = self.detail == Some(crate::popup::Detail::Calendar) || self.calendar_surface();

        if open != self.clock_open {
            self.clock_open = open;

            if let Some(rail) = &self.rail {
                self.dirty[rail.widgets.len()] = true;
            }
        }
    }

    /// Measure mode: dirty bit count, paint time in ns and pixel storage in bytes.
    fn report_paint(dirty: &[bool], start: std::time::Instant, backing_bytes: usize) {
        let message = if dirty[0] {
            "full-redraw"
        } else {
            "widget-redraw"
        };

        eprintln!(
            "{message} {} {} {backing_bytes}",
            dirty.iter().filter(|d| **d).count(),
            start.elapsed().as_nanos()
        );
    }

    fn report_reflow(&self, full: bool) {
        let moved = self
            .reflow
            .moved()
            .rects()
            .iter()
            .map(|rect| rect.height)
            .max();

        if moved.is_some() || !full && self.reflow.clips().next().is_some() {
            eprintln!("rail-reflow {}", moved.unwrap_or(0));
        }
    }

    fn sync_pointer_tints(&mut self, content: &Content, sample: u64) -> (bool, bool) {
        let enabled = sample != u64::MAX;
        let mut rail_moving = false;

        if let Some(rail) = &mut self.rail {
            rail_moving = enabled && rail.pointer.moving(sample, |_| true);

            if self.pointer_paint.rail_pending || rail_moving {
                for (index, dirty) in self.dirty.iter_mut().skip(1).enumerate() {
                    *dirty |= rail.pointer.amount(index, sample)
                        != rail.pointer.amount(index, rail.pointer_sample);
                }
            }

            rail.pointer_sample = sample;
        }

        let drawer_moving = self.sync_drawer_feedback(content, sample)
            || enabled
                && (self.drawer_pointer.moving(sample, |_| true)
                    || self.card_pointer.moving(sample, |_| true));

        if self.pointer_paint.drawer_pending || drawer_moving {
            self.reflow.expose(self.glass);
        }

        (rail_moving, drawer_moving)
    }

    pub fn paint(
        &mut self,
        mut frame: ViewFrame<'_, State, Option<stilra_ui::Damage>>,
        queue: &QueueHandle<State>,
        content: &mut Content,
        (desktop, frost): (&crate::desktop::Desktop, &stilra_app::Frost),
    ) -> Result<()> {
        let size = frame.size();
        let len = (size.width as usize)
            .checked_mul(size.height as usize)
            .filter(|n| *n <= i32::MAX as usize / 4)
            .ok_or_else(|| std::io::Error::other("panel too large"))?;
        self.prepare_rail(content, desktop, len);
        self.sync_clock_tint();
        let card_moving = self.sync_card(content.config.dock_motion);
        let section_moving = self.drawer.is_some()
            && self.section_motion.reveal_step(
                !self.section_closing,
                std::time::Instant::now(),
                content.config.dock_motion,
            );
        let moving = card_moving || section_moving;
        let closed_drawer = self.section_closing && !section_moving;

        let sample = content
            .config
            .dock_motion
            .pointer_sample(&self.pointer_paint.motion, stilra_wlclient::monotonic_ns());
        let (rail_moving, drawer_moving) = self.sync_pointer_tints(content, sample);

        let glass = self
            .drawer
            .map(|_| self.drawer_layout().glass)
            .unwrap_or_default();
        let launching =
            (!desktop.launches.is_empty()).then(|| (&desktop.launches, std::time::Instant::now()));
        let mut next_glow = stilra_ui::Damage::default();

        if let Some((launches, _)) = launching
            && let Some(rail) = &self.rail
        {
            for (index, widget) in rail.widgets.iter().enumerate() {
                if !widget.invisible()
                    && let Some(app) = rail.app_at(index)
                    && launches.contains(&app.key)
                    && let Some(rect) = crate::paint::dock_tile_rect(
                        &self.dock_preview,
                        index - rail.dock_start(),
                        widget.rect,
                    )
                {
                    next_glow.add(rect);
                }
            }
        }

        let mut glow_damage = self.launch_damage;

        for &rect in next_glow.rects() {
            glow_damage.add(rect);
        }

        if !moving
            && self.glass == glass
            && !closed_drawer
            && !self.dirty.iter().any(|d| *d)
            && self.reflow.clips().next().is_none()
            && self.reflow.moved().is_empty()
            && glow_damage.is_empty()
        {
            return Ok(());
        }

        let mut measurement = None;
        let surface = self.surface.as_ref().unwrap().clone();
        let mut region = std::mem::take(&mut self.frost_region);
        let mut shapes = std::mem::take(&mut self.shapes);
        let painted = frame.paint_frame(
            |slot| {
                let glass_damage = self.sync_glass(glass);
                measurement = frost.paint(
                    (&mut region, &surface, queue),
                    &mut shapes,
                    self.dirty[0],
                    |shapes| {
                        self.draw(
                            slot,
                            queue,
                            content,
                            shapes,
                            (launching, glow_damage.rects(), glass_damage),
                        )
                    },
                );
                (
                    SurfaceDamage::None,
                    moving || rail_moving || drawer_moving || !next_glow.is_empty(),
                )
            },
            |_| {},
        );
        self.shapes = shapes;
        self.frost_region = region;

        if painted? {
            stilra_app::profiling::milestone("rail-painted", [self.dirty[0].into(), 0, 0]);
            self.launch_damage = next_glow;
            self.pointer_paint.rail_pending = rail_moving;
            self.pointer_paint.drawer_pending = drawer_moving;

            if let Some((start, backing_bytes)) = measurement {
                self.report_reflow(self.dirty[0]);
                Self::report_paint(&self.dirty, start, backing_bytes);
            }

            self.dirty.fill(false);
            self.reflow.clear();

            if closed_drawer {
                // A waiting popup may map only after the glass-free commit.
                self.finish_drawer();
            }
        }

        Ok(())
    }

    fn draw(
        &mut self,
        slot: &mut BufferedFrame<'_, Option<stilra_ui::Damage>, State>,
        queue: &QueueHandle<State>,
        content: &mut Content,
        shapes: &mut Shapes,
        (launching, glow_damage, glass_damage): (
            Option<(&crate::desktop::Launches, std::time::Instant)>,
            &[stilra_ui::Rect],
            Option<stilra_ui::Rect>,
        ),
    ) -> Option<(std::time::Instant, usize)> {
        let start = content.measure.then(std::time::Instant::now);
        let (w, h) = self.logical;
        let size = slot.size();
        let width = size.width as usize;
        let drawer = self.drawer.map(|_| self.drawer_layout());
        let body = drawer.map(|_| self.full_drawer_layout().glass);
        let rail = self.rail.as_ref().unwrap();
        let sample = rail.pointer_sample;
        let marks = self.drawer_marks(sample);
        let view = self.card_view(sample);
        let surface = self.surface.as_ref().unwrap();
        let bounds = |index| damage::bounds(index, rail, w as i32, h as i32, drawer);

        let rows = |rect| stilra_ui::damage::pixel_rows(rect, self.scale, width);

        let mut changed = self.reflow.moved();
        let dirty_rects = self
            .dirty
            .iter()
            .enumerate()
            .filter(|&(_, dirty)| *dirty)
            .map(|(index, _)| bounds(index));
        let full = self.dirty[0];

        if !full {
            for rect in changed.rects() {
                surface.damage(rect.x, rect.y, rect.width, rect.height);
            }
        }

        for rect in dirty_rects
            .chain(self.reflow.clips())
            .chain(glow_damage.iter().copied())
        {
            for row in rows(rect) {
                self.pixels[row].fill(0)
            }

            let mut painter =
                Painter::new(&mut self.pixels, (w as i32, h as i32), self.scale, shapes)
                    .with_clip(rect);
            content.timed("rail", |content| {
                crate::paint::rail(
                    &mut painter,
                    (rail, h as i32),
                    content,
                    self.drawer,
                    self.clock_open,
                    (launching, &self.dock_preview),
                )
            });

            if let Some(((layout, drawer), body)) = drawer.zip(self.drawer).zip(body) {
                crate::paint::drawer(&mut painter, content, layout, marks, (drawer, body));

                if let Some(view) = &view
                    && rect.intersects(view.card.rect)
                {
                    painter.set_clip(rect.intersection(layout.glass.inset(2)));
                    crate::paint::card(&mut painter, content, *view, &self.options, drawer);
                }
            }

            let rect = glass_damage
                .filter(|_| full && glow_damage.is_empty())
                .unwrap_or(rect);
            changed.add(rect);
            surface.damage(rect.x, rect.y, rect.width, rect.height);

            if full {
                break;
            }
        }

        let len = width * size.height as usize;
        let backing_bytes = (self.pixels.capacity() + len * slot.slot_count()) * size_of::<u32>();
        slot.update_history(|history| {
            if let Some(stale) = history {
                for &rect in changed.rects() {
                    stale.add(rect);
                }
            }
        });
        let (memory, history) = slot.pixels();
        let stale = history.get_or_insert_with(|| {
            let mut damage = stilra_ui::Damage::default();
            damage.add_all(w as i32, h as i32);
            damage
        });

        content.timed("slot-copy", |_| {
            for &rect in stale.rects() {
                for row in rows(rect) {
                    memory.copy_pixels(row.start, &self.pixels[row]);
                }
            }
        });

        stale.clear();

        start.map(|start| {
            let edge = drawer.filter(|_| full).map(|layout| layout.glass.y);
            surface.frame(queue, crate::protocol::MeasuredFrame::new(edge, self));
            (start, backing_bytes)
        })
    }
}
