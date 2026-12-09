mod cursor;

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
    /// The initial request attaches the cursor plane with the built-in arrow: `place`
    /// must detach it again when the frame draws the pointer itself.
    fn reattached_cursor_plane(plane: &mut Option<super::CursorPlane>) {
        if let Some(plane) = plane {
            plane.visible = true;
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

    /// The driver refused the HDR modeset: the connector and the plan become SDR
    /// with `reason`, and the frame is drawn again. Only for an HDR output.
    fn fall_back_to_sdr(&mut self, state: &mut State, reason: &str) -> Result<()> {
        state.output_color.take();
        stilra_log::warn!(
            "kms",
            "HDR {reason}; retrying SDR with {}",
            self.plan.color.values(true)
        );
        self.plan.fall_back_to_sdr(reason.to_owned());

        self.redraw_sdr(state)
    }

    fn redraw_sdr(&mut self, state: &mut State) -> Result<()> {
        state.set_output_color(Default::default());
        state.dirty.add(state.bounds());

        for p in &self.plan.color.settings {
            self.initial.set(
                self.plan.connector,
                &self.plan.card.scalar_property(p.id)?,
                p.sdr,
            )?;
        }

        if self.plan.color.sdr_format == drm::XR30 {
            return self.draw(state);
        }

        let sdr = [
            super::Buffer::new(&self.plan, super::plan::FORMAT)?,
            super::Buffer::new(&self.plan, super::plan::FORMAT)?,
        ];
        let old_buffers = std::mem::replace(&mut self.buffers, sdr);
        self.draw(state)?;

        drop(old_buffers);

        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    pub fn draw(&mut self, s: &mut State) -> Result<()> {
        if self.phase != super::Phase::Active || self.pending.is_some() || s.exit {
            return Ok(());
        }

        // The DDC white settled: signalling follows the renderer, once.
        if let Some(white) = s.take_max_fall_signal()
            && let Err(reason) = self.recommit_max_fall(white)
        {
            stilra_log::warn!("hdr", "MaxFALL for the DDC white deferred ({reason})");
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

        if self.cursor_moved
            && stilra_trace::profile::enabled()
            && let Some(reason) = self.cursor_refusal(s, enabled)
        {
            crate::profile::motion::refused(reason);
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
            Self::reattached_cursor_plane(&mut self.cursor_plane);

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

        // Ask the driver about the HDR modeset first: a refusal picks SDR before
        // any frame of the failed configuration is committed.
        if self.modeset
            && self.plan.color.hdr.is_some()
            && s.output_color.is_some()
            && let Err(e) = req.commit(drm::TEST_ONLY | drm::ALLOW_MODESET, 0)
        {
            return self.fall_back_to_sdr(s, &format!("TEST_ONLY check rejected ({e})"));
        }

        let flags = drm::PAGE_FLIP_EVENT
            | if self.modeset {
                drm::ALLOW_MODESET
            } else {
                drm::NONBLOCK
            };
        s.seq += 1;
        let seq = s.seq;
        let cpu_cursor = software && !(gpu && s.cursor.pass.is_some());
        s.cursor.path = match (cpu_cursor, software) {
            (false, true) => "gpu-pass",
            (false, false) => "plane",
            _ => "cpu",
        };
        frame_trace::planes(seq, cpu_cursor, self.cursor_plane.is_some() && !software);
        crate::profile::motion::cursor_path(match s.cursor.path {
            "plane" => crate::profile::motion::PATH_PLANE,
            "gpu-pass" => crate::profile::motion::PATH_GPU_PASS,
            _ => crate::profile::motion::PATH_CPU,
        });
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

            if s.output_color.is_some() {
                return self.fall_back_to_sdr(s, &format!("modeset rejected ({e})"));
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
