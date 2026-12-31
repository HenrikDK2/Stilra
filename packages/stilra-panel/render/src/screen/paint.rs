mod measure;
mod prepare;

use super::*;
use panel_session::{Desktop, Launches};
use std::io::Result;
use stilra_app::ViewFrame;
use stilra_wlclient::{BufferedFrame, SurfaceDamage};
use wayland_client::QueueHandle;

/// The shared state outside the screen that its surface is painted from.
pub struct ScreenScene<'a> {
    pub desktop: &'a Desktop,
    pub frost: &'a stilra_app::Frost,
    pub output: stilra_wlclient::OutputId,
}

/// Launch glow and glass changes that the next rail and drawer draw must cover.
struct DrawMarks<'a> {
    launching: Option<(&'a Launches, std::time::Instant)>,
    glow_damage: &'a [stilra_ui::Rect],
    glass_damage: Option<stilra_ui::Rect>,
}

impl Screen {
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
                && (self.drawer_input.pointer.moving(sample, |_| true)
                    || self.drawer_input.card_pointer.moving(sample, |_| true));

        if self.pointer_paint.drawer_pending || drawer_moving {
            self.reflow.expose(self.glass);
        }

        (rail_moving, drawer_moving)
    }

    pub fn launch_glow(&self, launches: Option<&Launches>) -> stilra_ui::Damage {
        let mut damage = stilra_ui::Damage::default();

        if let Some(launches) = launches
            && let Some(rail) = &self.rail
        {
            for (index, widget) in rail.widgets.iter().enumerate() {
                if !widget.invisible()
                    && let Some(app) = rail.app_at(index)
                    && launches.contains(&app.key)
                    && let Some(rect) = panel_rail::paint::dock_tile_rect(
                        &self.dock_preview,
                        index - rail.dock_start(),
                        widget.rect,
                    )
                {
                    damage.add(rect.union(panel_rail::paint::symmetric_tile(rect, self.scale)));
                }
            }
        }

        damage
    }

    pub fn paint<S: crate::PanelQueue>(
        &mut self,
        mut frame: ViewFrame<'_, S, Option<stilra_ui::Damage>>,
        queue: &QueueHandle<S>,
        content: &mut Content,
        scene: ScreenScene<'_>,
    ) -> Result<()> {
        let size = frame.size();
        let len = (size.width as usize)
            .checked_mul(size.height as usize)
            .filter(|n| *n <= i32::MAX as usize / 4)
            .ok_or_else(|| std::io::Error::other("panel too large"))?;
        self.prepare_rail(content, (scene.desktop, scene.output), len);
        self.sync_clock_tint();
        let card_moving = self.sync_card(content.config.dock_motion);
        let section_moving = self.drawer.is_some()
            && self.section_motion.reveal_step(
                !self.section_closing,
                std::time::Instant::now(),
                content.config.dock_motion,
            );

        let closed_drawer = self.section_closing && !section_moving;

        let now = stilra_wlclient::monotonic_ns();
        let sample = content
            .config
            .dock_motion
            .pointer_sample(&self.pointer_paint.motion, now);
        let scrolling = self.sync_history(now, sample != u64::MAX);
        let moving = card_moving || section_moving || scrolling;
        let (rail_moving, drawer_moving) = self.sync_pointer_tints(content, sample);

        let glass = self
            .drawer
            .map(|_| self.drawer_layout().glass)
            .unwrap_or_default();
        let launching = (!scene.desktop.launches.is_empty())
            .then(|| (&scene.desktop.launches, stilra_sys::time::instant()));
        let next_glow = self.launch_glow(launching.map(|(launches, _)| launches));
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

        let _stall = stilra_log::StallGuard::start("panel-render", "screen_paint", 16);
        let mut measurement = None;
        let Some(surface) = self.surface.clone() else {
            return Ok(());
        };
        let mut region = std::mem::take(&mut self.frost_region);
        let mut shapes = std::mem::take(&mut self.shapes);
        let painted = frame.paint_frame(
            |slot| {
                let glass_damage = self.sync_glass(glass);
                measurement = scene.frost.paint(
                    (&mut region, &surface, queue),
                    &mut shapes,
                    self.dirty[0],
                    |shapes| {
                        self.draw(
                            slot,
                            queue,
                            content,
                            shapes,
                            DrawMarks {
                                launching,
                                glow_damage: glow_damage.rects(),
                                glass_damage,
                            },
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

    fn draw<S: crate::PanelQueue>(
        &mut self,
        slot: &mut BufferedFrame<'_, Option<stilra_ui::Damage>, S>,
        queue: &QueueHandle<S>,
        content: &mut Content,
        shapes: &mut Shapes,
        damaged: DrawMarks<'_>,
    ) -> Option<(std::time::Instant, usize)> {
        let start = content.measure.then(std::time::Instant::now);
        let (w, h) = self.logical;
        let size = slot.size();
        let width = size.width as usize;
        let drawer = self.drawer.map(|_| self.drawer_layout());
        let body = drawer.map(|_| self.full_drawer_layout().glass);
        let rail = self.rail.as_ref().expect("prepare_rail made it");
        let sample = rail.pointer_sample;
        let marks = self.drawer_marks(sample);
        let view = self.card_view(sample);
        let surface = self.surface.as_ref().expect("a painted screen is mapped");
        let bounds = |index| damage::bounds(index, rail, w as i32, h as i32, drawer);

        let rows = |rect| stilra_ui::damage::pixel_rows(rect, self.scale, width);

        let mut changed = self.reflow.moved();
        let dirty_rects = self
            .dirty
            .iter()
            .enumerate()
            .skip(1)
            .filter(|&(_, dirty)| *dirty)
            .map(|(index, _)| bounds(index));
        let full = self.dirty[0];
        let clips = damage::widget_clips(dirty_rects)
            .chain(self.reflow.clips())
            .chain(damaged.glow_damage.iter().copied());
        damage::repaint(
            &mut changed,
            full.then(|| bounds(0)),
            damaged.glass_damage,
            clips,
            |rect| {
                for row in rows(rect) {
                    self.pixels[row].fill(0)
                }

                let mut painter =
                    Painter::new(&mut self.pixels, (w as i32, h as i32), self.scale, shapes)
                        .with_clip(rect);
                content.timed("rail", |content| {
                    let view = panel_rail::paint::RailView {
                        rail,
                        height: h as i32,
                        drawer: self.drawer,
                        calendar_open: self.clock_open,
                        launching: damaged.launching,
                        preview: &self.dock_preview,
                    };
                    panel_rail::paint::rail(&mut painter, content, view)
                });

                if let Some(((layout, drawer), body)) = drawer.zip(self.drawer).zip(body) {
                    crate::dashboard_paint::drawer(
                        &mut painter,
                        content,
                        layout,
                        marks,
                        (drawer, body),
                    );

                    if let Some(view) = &view
                        && rect.intersects(view.card.rect)
                    {
                        painter.set_clip(rect.intersection(layout.glass.inset(2)));
                        crate::dashboard_paint::card(
                            &mut painter,
                            content,
                            *view,
                            &self.options,
                            drawer,
                        );
                    }
                }
            },
        );

        // Submit this frame's disjoint changes before accumulating slot history.
        // Surface damage would join distant widgets under a viewport.
        for &rect in changed.rects() {
            slot.damage(stilra_app::buffer_damage(rect, self.scale));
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
            copy_stale_rows(&self.pixels, stale, rows, |start, slice| {
                memory.copy_pixels(start, slice)
            });
        });

        start.map(|start| {
            let edge = drawer.filter(|_| full).map(|layout| layout.glass.y);
            surface.frame(queue, crate::MeasuredFrame::new(edge, self));
            (start, backing_bytes)
        })
    }
}

fn copy_stale_rows<I: Iterator<Item = std::ops::Range<usize>>>(
    pixels: &[u32],
    stale: &mut stilra_ui::Damage,
    rows: impl Fn(stilra_ui::Rect) -> I,
    mut copy: impl FnMut(usize, &[u32]),
) {
    for &rect in stale.rects() {
        for row in rows(rect) {
            copy(row.start, &pixels[row]);
        }
    }
    stale.clear();
}
