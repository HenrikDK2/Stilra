mod cursor;
mod dumb;
pub(super) mod reuse;

use dumb::paint_dumb;

use super::{
    Session,
    cursor::Target,
    frame_trace,
    plan::{self, Result},
};
use crate::{render::direct::PresentPath, state::State, trace::Event};
use stilra_sys_display::drm;

impl Session<'_> {
    /// The driver refused the HDR modeset: the connector and the plan become SDR
    /// with `reason`, and the frame is drawn again. Only for an HDR output.
    fn fall_back_to_sdr(&mut self, state: &mut State, reason: &str) -> Result<()> {
        state.render.output_color.take();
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
            return self.draw(state, None);
        }

        let sdr = [
            super::Buffer::new(&self.plan, super::plan::FORMAT)?,
            super::Buffer::new(&self.plan, super::plan::FORMAT)?,
        ];
        let old_buffers = std::mem::replace(&mut self.buffers, sdr);
        self.draw(state, None)?;

        drop(old_buffers);

        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    pub fn draw(
        &mut self,
        s: &mut State,
        input: Option<&mut wayland_server::Display<State>>,
    ) -> Result<()> {
        s.discard_blanked_damage();

        if self.power_gate(s)? {
            return Ok(());
        }

        if !self.retry_flip.ready(self.phase, self.due) || self.pending.is_some() || s.exit {
            return Ok(());
        }

        // Without a flip, the watched render fence must retire the previous
        // GPU work before another frame can use or release its buffers.
        if self.retry_flip.pending()
            && s.render
                .gpu
                .as_ref()
                .is_some_and(|gpu| gpu.core.capture.holds_fence())
        {
            return Ok(());
        }

        // The DDC white settled: signalling follows the renderer, once.
        if let Some(white) = s.take_max_fall_signal()
            && let Err(reason) = self.recommit_max_fall(white)
        {
            stilra_log::warn!("hdr", "MaxFALL for the DDC white deferred ({reason})");
        }

        let enabled = self.plan.vrr.enabled(super::pacing::vrr_wants(s));
        let changed = enabled != self.enabled;

        if self.vblank.pending() && (s.dirty.is_empty() || changed || super::pacing::may_tear(s)) {
            return Ok(());
        }

        // The seat also moves on pointer warps and survives a VT switch.
        let position = (s.hover.position.0 as i32, s.hover.position.1 as i32);

        if (self.cursor.x, self.cursor.y) != position {
            (self.cursor.x, self.cursor.y) = position;
            self.cursor_moved |= s.cursor_motion_needs_frame();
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

        s.flush_before_compose(input)?;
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
        let vulkan = gpu || paint_dumb(&mut self.buffers, self.next, self.cursor, s, software)?;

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
            initial = super::prepared::initial_request(&self.plan, &self.initial)?;
            super::power::retrain(&self.power, &self.plan, &mut initial)?;
            Self::reattached_cursor_plane(&mut self.cursor_plane);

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
            p.place(
                req,
                Target::of(self.cursor, self.plan.crtc, software, s),
                &s.cursor,
            )?;
        }

        let seq = s.seq + 1;
        let reused = self.modeset && {
            self.watchdog.restart();
            let presented = reuse::present(&self.plan, &self.blobs, req, seq);
            self.watchdog.restart();
            s.trace
                .push(Event::Number("kms-link-reused", u64::from(presented)));
            presented
        };

        // Ask the driver about the HDR modeset first: a refusal picks SDR before
        // any frame of the failed configuration is committed.
        if self.modeset
            && !reused
            && self.plan.color.hdr.is_some()
            && s.render.output_color.is_some()
            && let Err(e) = req.commit(drm::TEST_ONLY | drm::ALLOW_MODESET, 0)
        {
            let wake = (&mut self.power, &mut self.uevents);

            if super::power::wake_refused(wake, self.poll, &self.plan, s, &e) {
                return Ok(());
            }

            return self.fall_back_to_sdr(s, &format!("TEST_ONLY check rejected ({e})"));
        }

        let cpu_cursor = software && !(vulkan && s.cursor.pass.is_some());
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
        let mut commit = |request: &drm::AtomicRequest, state: &mut State| {
            let result = if reused {
                Ok(())
            } else {
                // Give the blocking modeset and the work following it separate deadlines.
                self.watchdog.restart();
                let flags = drm::PAGE_FLIP_EVENT | drm::ALLOW_MODESET;
                let result = frame_trace::atomic(seq, false, || request.commit(flags, seq));
                self.watchdog.restart();
                result
            };
            self.restore_color.committed(&self.plan.color, &result);
            state.scanout_modeset(self.plan.crtc, &result);
            result
        };

        let result = if self.modeset {
            if self.flip_mode == super::FlipMode::Async {
                self.flip_mode = super::FlipMode::Vsync;
            }

            commit(req, s)
        } else {
            self.retry_flip.submit(
                &mut self.flip_mode,
                seq,
                s.async_flip && !enabled,
                |flags, seq| req.commit(flags, seq),
            )
        };

        if self.retry_flip.pending() {
            return self.retry_repaint(s);
        }

        s.seq = seq;
        frame_trace::present_mode(
            seq,
            s,
            &self.plan.vrr,
            self.modeset,
            &self.flip_mode,
            enabled,
        );

        if let Err(e) = result {
            let wake = (&mut self.power, &mut self.uevents);

            if self.modeset && super::power::wake_refused(wake, self.poll, &self.plan, s, &e) {
                return Ok(());
            }

            if !self.modeset {
                return Err(super::flip::rejected(s, e));
            }

            if s.render.output_color.is_some() {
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
            s.dirty.add(s.bounds());
            self.buffers[self.next].damage.add(s.bounds());
            paint_dumb(&mut self.buffers, self.next, self.cursor, s, true)?;
            let fb = self.buffers[self.next].fb.id;
            req.set(self.plan.plane, &self.fb, fb.into())?;
            commit(req, s)?;
            self.buffers[self.next ^ 1].damage.add(s.bounds());
        }

        if changed || self.modeset {
            s.trace.push(Event::Number("kms-vrr", u64::from(enabled)));
        }

        self.enabled = enabled;

        if self.modeset {
            self.modeset = false;
            self.power_woke(s);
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
