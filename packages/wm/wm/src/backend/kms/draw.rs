use super::{Session, plan::Result};
use crate::{render::direct::PresentPath, state::State, trace::Event};
use stilra_sys::drm;

impl super::FlipMode {
    fn submit(
        &mut self,
        request: &drm::AtomicRequest,
        flags: u32,
        seq: u64,
        asynchronous: bool,
    ) -> std::io::Result<()> {
        if *self == Self::AsyncRejected {
            return request.commit(flags, seq);
        }

        if asynchronous {
            if request.commit(flags | drm::PAGE_FLIP_ASYNC, seq).is_ok() {
                *self = Self::Async;
                return Ok(());
            }

            request.commit(flags, seq)?;
            *self = Self::AsyncRejected;
        } else {
            request.commit(flags, seq)?;
            *self = Self::Vsync;
        }

        Ok(())
    }
}

impl Session<'_> {
    fn submit_callbacks(s: &mut State) {
        s.dma_release.submit();
        s.submit_feedback();

        for f in &mut s.surfaces {
            f.submitted_callbacks = if f.rect.is_some() {
                f.committed_callbacks
            } else {
                0
            };
        }
    }

    fn paint_dumb(&mut self, state: &mut State, software_cursor: bool) -> Result<()> {
        if state.presented.is_some() || state.output_color.is_none() {
            for r in state.dirty.iter() {
                for b in &mut self.buffers {
                    b.damage.add(r)
                }
            }
        }

        state.compose();

        if let Some(output) = &mut state.output_color
            && let super::Pixels::Pending(damage) = &mut output.pixels
        {
            for r in damage.iter() {
                for b in &mut self.buffers {
                    b.damage.add(r);
                }
            }

            damage.clear();
        }

        self.buffers[self.next].paint(state, software_cursor.then_some(self.cursor))?;

        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    pub fn draw(&mut self, s: &mut State) -> Result<()> {
        if !self.active || self.pending.is_some() || s.exit {
            return Ok(());
        }

        let id = s.model.current();
        let driver = id.and_then(|id| {
            s.surfaces
                .iter()
                .find(|f| f.id == id && f.rect.is_some())
                .map(|f| (id, f.commit_generation))
        });
        let enabled = self.plan.floor > 0
            && driver.is_some()
            && (self.plan.policy == "always"
                || (self.plan.policy == "fullscreen"
                    && id.is_some_and(|id| s.model.fullscreen(id) && s.allows_adaptive_sync(id))));
        let changed = enabled != self.enabled;
        self.note_cursor_image(&s.cursor);

        if !self.modeset && !changed && !self.due {
            if enabled && driver == self.driver {
                return Ok(());
            }

            if s.dirty.iter().next().is_none() && !self.cursor_moved {
                if !enabled && s.pending_callbacks() {
                    self.plan
                        .card
                        .next_vblank(self.plan.pipe, self.vblank_cookie)?;
                    self.pending = Some(self.vblank_cookie);
                    self.vblank_cookie = self.vblank_cookie.wrapping_sub(1);
                    Self::submit_callbacks(s);
                }

                return Ok(());
            }
        }

        let software = self.cursor_in_software(s);
        let allow =
            self.cursor_plane.is_some() && !software && self.buffers[self.next].matches_output(s);
        s.direct_target = if allow {
            |_| PresentPath::DirectCopy
        } else {
            |_| PresentPath::Compose
        };

        // A dma-buf presents directly only on the primary plane; a refused plane falls
        // back to copying it into the scanout buffer, which needs the same target.
        s.direct_dmabuf = allow && s.planes.is_some();
        s.prepare_present();
        let gpu = self.scan_out(s, software)?;

        if !gpu {
            self.paint_dumb(s, software)?;
        }

        let b = &mut self.buffers[self.next];

        let mut initial;

        let req = if self.modeset {
            initial = self.initial.clone();

            for id in self.plan.card.plane_ids()? {
                if id == self.plan.plane || Some(id) == self.plan.cursor {
                    continue;
                }

                let p = self.plan.card.plane(id)?;

                if p.crtc == self.plan.crtc {
                    for key in ["FB_ID", "CRTC_ID"] {
                        let prop = p
                            .properties
                            .get(key)
                            .ok_or("missing plane attachment property")?;
                        initial.set(id, &self.plan.card.scalar_property(prop.id)?, 0)?;
                    }
                }
            }

            &mut initial
        } else {
            &mut self.flip
        };
        req.set(self.plan.plane, &self.fb, b.fb.into())?;
        super::scanout::apply(self.scanout_device.as_ref(), s, req)?;

        if let Some(prop) = &self.vrr {
            req.set(self.plan.crtc, prop, enabled.into())?
        }

        if let Some(p) = &mut self.cursor_plane {
            p.place(req, self.cursor, &s.cursor, self.plan.crtc)?;
        }

        let flags = drm::PAGE_FLIP_EVENT
            | if self.modeset {
                drm::ALLOW_MODESET
            } else {
                drm::NONBLOCK
            };
        s.seq += 1;
        let seq = s.seq;
        let commit = |request: &drm::AtomicRequest| {
            // Give the blocking modeset and the work following it separate deadlines.
            self.watchdog.restart();
            let result = request.commit(flags, seq);
            self.watchdog.restart();
            result
        };

        let result = if self.modeset {
            if self.flip_mode == super::FlipMode::Async {
                self.flip_mode = super::FlipMode::Vsync;
            }

            commit(req)
        } else {
            self.flip_mode.submit(req, flags, seq, s.async_flip)
        };

        if let Err(e) = result {
            if !self.modeset {
                return Err(e.into());
            }

            if s.output_color.take().is_some() {
                eprintln!("HDR modeset rejected ({e}); using SDR");
                s.set_output_color(Default::default());
                s.dirty.add(s.bounds());

                for p in &self.plan.color.settings {
                    self.initial.set(
                        self.plan.connector,
                        &self.plan.card.scalar_property(p.id)?,
                        p.sdr,
                    )?;
                }

                if self.plan.color.sdr_format == drm::XR30 {
                    return self.draw(s);
                }

                let sdr = [
                    super::Buffer::new(self.plan, super::plan::FORMAT)?,
                    super::Buffer::new(self.plan, super::plan::FORMAT)?,
                ];
                let old_buffers = std::mem::replace(&mut self.buffers, sdr);
                self.draw(s)?;

                for old in old_buffers {
                    self.plan.card.remove_fb(old.fb)?;
                }

                return Ok(());
            }

            let Some(p) = self.cursor_plane.take() else {
                return Err(e.into());
            };

            eprintln!("cursor plane rejected ({e}); using software cursor");
            req.set(p.id, &p.fb, 0)?;
            req.set(p.id, &p.crtc, 0)?;
            self.initial.set(p.id, &p.fb, 0)?;
            self.initial.set(p.id, &p.crtc, 0)?;
            s.direct_target = |_| PresentPath::Compose;
            s.prepare_present();
            s.compose();
            b.damage.add(s.bounds());
            b.paint(s, Some(self.cursor))?;
            commit(req)?;
            self.buffers[self.next ^ 1].damage.add(s.bounds());
        }

        let previously_enabled = std::mem::replace(&mut self.enabled, enabled);

        if self.modeset {
            self.modeset = false;
            self.open_inputs(s)?;
        }

        self.cursor_moved = false;
        s.trace.push(Event::Number("frame", s.seq));
        Self::submit_callbacks(s);
        self.pending = Some(s.seq);

        if let Some(scanout) = &mut s.scanout {
            scanout.committed();
        }

        self.next ^= 1;
        self.driver = driver;
        self.due = false;

        if previously_enabled {
            self.timer.set(0)?
        }

        Ok(())
    }
}
