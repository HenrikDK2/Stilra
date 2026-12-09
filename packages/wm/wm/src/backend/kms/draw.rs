use super::{Session, frame_trace, plan::Result};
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
            return frame_trace::atomic(seq, false, || request.commit(flags, seq));
        }

        if asynchronous {
            if frame_trace::atomic(seq, false, || {
                request.commit(flags | drm::PAGE_FLIP_ASYNC, seq)
            })
            .is_ok()
            {
                *self = Self::Async;
                return Ok(());
            }

            frame_trace::atomic(seq, false, || request.commit(flags, seq))?;
            *self = Self::AsyncRejected;
        } else {
            frame_trace::atomic(seq, false, || request.commit(flags, seq))?;
            *self = Self::Vsync;
        }

        Ok(())
    }
}

impl Session<'_> {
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

    /// Whether moving the cursor plane alone shows this frame: the scene is unchanged,
    /// every swapchain image is current and the shown frame is a GPU frame that needs
    /// neither the cursor, HDR output stage, banner nor a capture composed into it.
    fn cursor_only(&self, s: &State, variable: bool) -> bool {
        let Some(plane) = &self.cursor_plane else {
            return false;
        };

        self.cursor_moved
            && s.dirty.is_empty()
            && self.shown_gpu
            && !self.scanned_out
            && !self.modeset
            && !variable
            && self.flip_mode == super::FlipMode::Vsync
            && !super::pacing::may_tear(s)
            && plane.visible
            && plane.fits(&s.cursor)
            && !s.profile_capture.software_cursor()
            && !s.capture.blocks_direct()
            && s.output_color.is_none()
            && s.sdr_output.is_none()
            && s.banner.is_none()
            && s.presented.is_none()
            && !s.dma_release.pending()
            && s.gpu_images_clean()
    }

    /// Re-commit the shown framebuffer with only the cursor plane changed: no GPU draw,
    /// swapchain acquire or render fence. `false` leaves the frame to the full path.
    fn commit_cursor(&mut self, s: &mut State) -> Result<bool> {
        let Some(plane) = &mut self.cursor_plane else {
            return Ok(false);
        };

        let mut request = self.plan.card.atomic_request();
        plane.place(&mut request, self.cursor, &s.cursor, self.plan.crtc, false)?;
        let seq = s.seq + 1;
        self.watchdog.restart();
        let result = frame_trace::atomic(seq, false, || {
            request.commit(drm::PAGE_FLIP_EVENT | drm::NONBLOCK, seq)
        });
        self.watchdog.restart();

        if result.is_err() {
            return Ok(false);
        }

        s.seq = seq;
        stilra_trace::profile::instant!("frame-cursor-only", [seq, 0, 0, 0]);
        frame_trace::planes(seq, false, true);
        self.timing.cursor_only();
        self.cursor_moved = false;
        s.trace_frame(Some(s.outputs[0].id), seq, true);
        super::timing::submit(s);
        self.pending = Some(seq);
        self.cursor_flip = Some(seq);

        Ok(true)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    pub fn draw(&mut self, s: &mut State) -> Result<()> {
        if self.phase != super::Phase::Active || self.pending.is_some() || s.exit {
            return Ok(());
        }

        let enabled = self.plan.vrr.enabled(s);
        let changed = enabled != self.enabled;

        if self.callback_vblank.is_some()
            && (s.dirty.is_empty() || changed || super::pacing::may_tear(s))
        {
            return Ok(());
        }

        // The seat also moves on pointer warps and survives a VT switch.
        let position = (s.host.position.0 as i32, s.host.position.1 as i32);

        if (self.cursor.x, self.cursor.y) != position {
            (self.cursor.x, self.cursor.y) = position;
            self.cursor_moved = true;
        }

        self.note_cursor_image(&s.cursor);

        if !self.modeset && !changed {
            if s.dirty.is_empty()
                && !self.cursor_moved
                && (!s.pending_callbacks() || self.queue_vblank(s)?)
            {
                self.cancel_repaint()?;
                return Ok(());
            }

            if !enabled && self.wait_for_repaint(s.seq.wrapping_add(1))? {
                return Ok(());
            }
        }

        self.cancel_repaint()?;

        if !changed && self.cursor_only(s, enabled) && self.commit_cursor(s)? {
            return Ok(());
        }

        let compose = frame_trace::begin(s, enabled, || self.timing.predicted());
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

        drop(compose);

        // A GPU frame is ready once its fence signals; the flip event reports that time.
        if gpu {
            self.timing.compose_done(stilra_sys::time::monotonic_ns());
        } else {
            self.timing.frame_done(stilra_sys::time::monotonic_ns());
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
        req.set(self.plan.plane, &self.fb, b.fb.id.into())?;
        super::scanout::apply(self.scanout_device.as_ref(), s, req)?;

        if let Some(prop) = &self.vrr {
            req.set(self.plan.crtc, prop, enabled.into())?
        }

        if let Some(p) = &mut self.cursor_plane {
            p.place(req, self.cursor, &s.cursor, self.plan.crtc, software)?;
        }

        let flags = drm::PAGE_FLIP_EVENT
            | if self.modeset {
                drm::ALLOW_MODESET
            } else {
                drm::NONBLOCK
            };
        s.seq += 1;
        let seq = s.seq;
        frame_trace::planes(seq, software, self.cursor_plane.is_some() && !software);
        let commit = |request: &drm::AtomicRequest| {
            // Give the blocking modeset and the work following it separate deadlines.
            self.watchdog.restart();
            let result = frame_trace::atomic(seq, false, || request.commit(flags, seq));
            self.watchdog.restart();
            result
        };

        let result = if self.modeset {
            if self.flip_mode == super::FlipMode::Async {
                self.flip_mode = super::FlipMode::Vsync;
            }

            commit(req)
        } else {
            self.flip_mode
                .submit(req, flags, seq, s.async_flip && !enabled)
        };

        frame_trace::present_mode(
            seq,
            s,
            &self.plan.vrr,
            self.modeset,
            &self.flip_mode,
            enabled,
        );

        if let Err(e) = result {
            if !self.modeset {
                stilra_trace::profile::instant!(
                    "frame-rejected",
                    [
                        seq,
                        u64::from(s.outputs[0].id),
                        s.outputs[0].refresh_period_ns(),
                        1
                    ]
                );
                return Err(e.into());
            }

            if s.output_color.take().is_some() {
                stilra_log::warn!(
                    "kms",
                    "HDR modeset rejected ({e}); retrying SDR with {}",
                    self.plan.color.values(true)
                );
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
                    super::Buffer::new(&self.plan, super::plan::FORMAT)?,
                    super::Buffer::new(&self.plan, super::plan::FORMAT)?,
                ];
                let old_buffers = std::mem::replace(&mut self.buffers, sdr);
                self.draw(s)?;

                drop(old_buffers);

                return Ok(());
            }

            let Some(p) = self.cursor_plane.take() else {
                return Err(e.into());
            };

            stilra_log::warn!("kms", "cursor plane rejected ({e}); using software cursor");
            req.set(p.id, &p.fb, 0)?;
            req.set(p.id, &p.crtc, 0)?;
            self.initial.set(p.id, &p.fb, 0)?;
            self.initial.set(p.id, &p.crtc, 0)?;
            s.direct_target = |_| PresentPath::Compose;
            s.prepare_present();
            s.compose();
            b.damage.add(s.bounds());
            b.paint(s, Some(self.cursor))?;
            req.set(self.plan.plane, &self.fb, b.fb.id.into())?;
            commit(req)?;
            self.buffers[self.next ^ 1].damage.add(s.bounds());
        }

        if changed || self.modeset {
            s.trace.push(Event::Number("kms-vrr", u64::from(enabled)));
        }

        self.enabled = enabled;

        if self.modeset {
            self.modeset = false;
            self.reconcile_inputs(s)?;
        }

        self.cursor_moved = false;
        s.trace_frame(Some(s.outputs[0].id), s.seq, true);
        super::timing::submit(s);
        self.pending = Some(s.seq);
        self.shown_gpu = gpu;

        if let Some(scanout) = &mut s.scanout {
            scanout.committed();
        }

        self.next ^= 1;

        Ok(())
    }
}
