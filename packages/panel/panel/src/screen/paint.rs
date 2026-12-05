use super::*;
use stilra_wlclient::Size;

impl Screen {
    fn available_slot(
        &mut self,
        width: usize,
        height: usize,
        id: u32,
        shm: &WlShm,
        queue: &QueueHandle<State>,
    ) -> Result<Option<usize>> {
        if let Some(index) = self.slots.iter().position(|slot| !slot.busy) {
            return Ok(Some(index));
        }

        if self.slots.len() >= 2 {
            return Ok(None);
        }

        let mut slot = Slot::new(width, height, id, shm, queue)?;
        slot.stale
            .add_all(self.logical.0 as i32, self.logical.1 as i32);
        self.slots.push(slot);
        Ok(Some(self.slots.len() - 1))
    }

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
            self.reflow =
                super::reflow::repaint(self.logical.0 as i32, self.logical.1 as i32, self.scale);
            self.apply_live();
            self.pixels.resize(len, 0);
        }
    }

    /// Repaints the rail clock when the calendar popup opens or closes.
    fn sync_clock_tint(&mut self) {
        let open = self.detail == Some(crate::popup::Detail::Calendar);

        if open != self.clock_open {
            self.clock_open = open;

            if let Some(rail) = &self.rail {
                self.dirty[rail.widgets.len()] = true;
            }
        }
    }

    /// Advances the detail card animation; true while it needs another frame. Each
    /// animation frame repaints the whole surface because the rows move.
    fn sync_card(&mut self) -> bool {
        let wanted = self.wanted_card();
        let moving = self.expand.step(wanted, std::time::Instant::now());

        if moving && let Some(first) = self.dirty.first_mut() {
            *first = true;
        }

        moving
    }

    fn drawer_marks(&self) -> crate::paint::Marks {
        crate::paint::Marks {
            hover: self.drawer_pointer.hovered(),
            focus: self.drawer_focus.current(),
            open: self.drawer.and(self.expand.slot),
            battery: self.battery,
        }
    }

    /// What the open detail card paints, while one shows.
    fn card_view(&self) -> Option<crate::paint::CardView> {
        let card = self.drawer.and(self.drawer_card())?;
        let slot = self.expand.slot?;

        Some(crate::paint::CardView {
            card,
            control: crate::drawer::CONTROLS[slot],
            hover: self.card_hit.and_then(crate::drawer::CardHit::row),
        })
    }

    /// Repaints the surface when the dashboard glass grows or shrinks, for example
    /// when a detail card opens.
    fn sync_glass(&mut self) {
        let glass = match self.drawer {
            Some(_) => self.drawer_layout().glass,
            None => Default::default(),
        };

        if glass != self.glass {
            self.glass = glass;

            if let Some(first) = self.dirty.first_mut() {
                *first = true;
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

    fn upload(&mut self, changed: stilra_ui::Damage, index: usize, width: usize) {
        let surface = self.surface.as_ref().unwrap();

        for slot in &mut self.slots {
            for &rect in changed.rects() {
                slot.stale.add(rect);
            }
        }

        self.place_buffer(surface, Size::new(self.logical.0, self.logical.1));
        let slot = &mut self.slots[index];

        for &rect in slot.stale.rects() {
            for row in stilra_ui::damage::pixel_rows(rect, self.scale, width) {
                slot.memory.copy_pixels(row.start, &self.pixels[row])
            }
        }

        slot.stale.clear();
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

    pub fn paint(
        &mut self,
        id: u32,
        shm: &WlShm,
        queue: &QueueHandle<State>,
        content: &mut Content,
        desktop: &crate::desktop::Desktop,
    ) -> Result<()> {
        let (w, h) = self.logical;

        if w == 0 || h == 0 {
            return Ok(());
        }

        let (width, height) = self.buffer_dimensions()?;
        let len = width
            .checked_mul(height)
            .filter(|n| *n <= i32::MAX as usize / 4)
            .ok_or("panel too large")?;
        self.prepare_rail(content, desktop, len);
        self.sync_clock_tint();
        let moving = self.sync_card();
        self.sync_glass();

        if !self.dirty.iter().any(|d| *d)
            && self.reflow.clips().next().is_none()
            && self.reflow.moved().is_empty()
        {
            return Ok(());
        }

        let Some(i) = self.available_slot(width, height, id, shm, queue)? else {
            return Ok(());
        };

        let start = content.measure.then(std::time::Instant::now);
        let rail = self.rail.as_ref().unwrap();
        let drawer = self.drawer.map(|_| self.drawer_layout());
        let marks = self.drawer_marks();
        let view = self.card_view();
        let bounds = |index| damage::bounds(index, rail, w as i32, h as i32, drawer);

        let rows = |rect| stilra_ui::damage::pixel_rows(rect, self.scale, width);

        let surface = self.surface.as_ref().unwrap();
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

        for rect in dirty_rects.chain(self.reflow.clips()) {
            for row in rows(rect) {
                self.pixels[row].fill(0)
            }

            let mut painter = Painter::new(
                &mut self.pixels,
                w as i32,
                h as i32,
                self.scale,
                rect,
                &mut self.shapes,
            );
            content.timed("rail", |content| {
                painter.rail(rail, content, self.drawer, self.clock_open)
            });

            if let Some(layout) = drawer {
                painter.drawer(content, layout, marks);

                if let Some(view) = &view
                    && rect.intersects(view.card.rect)
                {
                    painter.card(content, *view, &self.options);
                }
            }

            changed.add(rect);
            surface.damage(rect.x, rect.y, rect.width, rect.height);

            if full {
                break;
            }
        }

        let backing_bytes = (self.pixels.capacity() + len * self.slots.len()) * size_of::<u32>();
        self.upload(changed, i, width);
        let surface = self.surface.as_ref().unwrap();

        if let Some(start) = start {
            surface.frame(queue, ());
            self.report_reflow(full);
            Self::report_paint(&self.dirty, start, backing_bytes);

            if self.dirty[0]
                && let Some(layout) = drawer
            {
                eprintln!("drawer-glass {}", layout.glass.y);
            }
        }

        self.dirty.fill(false);
        self.reflow.clear();
        let slot = &mut self.slots[i];
        slot.busy = true;

        // The next animation step paints when the compositor shows this one.
        if moving {
            surface.frame(queue, crate::protocol::CardFrame);
        }

        surface.attach(Some(&slot.buffer), 0, 0);
        surface.commit();
        Ok(())
    }
}
