mod cursor;
mod dumb;
pub(super) mod reuse;
mod steps;

use super::damage_clips::Clips;
use dumb::paint_dumb;
use steps::{commit_atomic, detach_cursor_plane, link_reused};
use wm_core::layout::Rect;

use super::{
    Buffer, Head,
    cursor::{CursorPlane, Target},
    frame_trace,
    plan::{self, Plan, Result},
    power::Power,
};
use crate::{render::direct::PresentPath, state::State};
use stilra_sys_display::drm;

/// What came of a frame.
pub(super) enum Drawn {
    /// It is queued, or put off, or there was nothing to show.
    Settled,
    /// It turned the display on, at the start or after a wake.
    Lit,
    /// An output that came back refused its first frame.
    Refused,
}

impl Head<'_> {
    /// The driver refused the HDR modeset: the connector and the plan become SDR
    /// with `reason`, and the frame is drawn again. Only for an HDR output.
    fn fall_back_to_sdr(&mut self, state: &mut State, reason: &str) -> Result<Drawn> {
        let tuning = state.render.output_color.take().map(|color| color.tuning);
        stilra_log::event!(
            self.returning.warn_level(),
            "kms",
            "HDR {reason}; retrying SDR with {}",
            self.plan.color.values(true)
        );
        self.plan.fall_back_to_sdr(reason.to_owned());

        self.redraw_sdr(state, tuning)
    }

    fn redraw_sdr(
        &mut self,
        state: &mut State,
        tuning: Option<wm_core::config::ColorTuning>,
    ) -> Result<Drawn> {
        state.set_output_color(Default::default());
        if let Some(tuning) = tuning {
            crate::render::sdr_output::configure(state, &tuning);
        }
        state.dirty.add(state.drawn_area());

        for p in &self.plan.color.settings {
            self.initial.set(
                self.plan.connector,
                &self.plan.card.scalar_property(p.id)?,
                p.sdr,
            )?;
        }

        if self.plan.color.sdr_format == drm::XR30 {
            return self.draw_frame(state, None);
        }

        let sdr = super::Buffer::pair(&self.plan, super::plan::FORMAT)?;
        let old_buffers = std::mem::replace(&mut self.buffers, sdr);
        let drawn = self.draw_frame(state, None)?;

        drop(old_buffers);

        Ok(drawn)
    }

    /// A busy flip repaints; a rejected plain flip commits the next frame as a full modeset.
    fn repaint_after_flip(
        &mut self,
        state: &mut State,
        result: &std::io::Result<()>,
    ) -> Result<()> {
        if let (false, Err(error)) = (self.retry_flip.pending(), result) {
            stilra_log::warn!(
                "kms",
                reason = error.kind(),
                "page flip rejected, repainting with a modeset"
            );
            self.modeset = true;
            self.pointer.moved = true;
        }

        self.retry_repaint(state)
    }

    pub(super) fn draw_frame(
        &mut self,
        state: &mut State,
        input: Option<&mut wayland_server::Display<State>>,
    ) -> Result<Drawn> {
        let Some((enabled, changed)) = self.frame_gate(state)? else {
            return Ok(Drawn::Settled);
        };
        self.clips.begin();
        let Some((gpu, vulkan, software)) = self.compose_or_wait(state, input, enabled)? else {
            return Ok(Drawn::Settled);
        };

        let b = &mut self.buffers[self.next];

        let mut initial = None;

        let req = if self.modeset {
            let mut req = super::prepared::initial_request(&self.plan, &self.initial)?;
            super::power::retrain(&self.power, &self.plan, &mut req)?;
            Self::reattached_cursor_plane(&mut self.pointer.plane);
            initial.insert(req)
        } else {
            &mut self.flip
        };
        req.set(self.plan.plane, &self.fb, b.fb_id().into())?;
        super::scanout::apply(self.scanout_device.as_ref(), state, self.modeset, req)?;
        // opt-switch: owner=lead since=2026-12-17
        let primary = (self.plan.plane, state.on_monitor(state.drawn_area()));
        self.clips
            .attach(&self.plan.card, primary, req, self.modeset)?;

        if let Some(prop) = &self.vrr.property {
            req.set(self.plan.crtc, prop, enabled.into())?
        }

        let target = Target::of(&self.pointer, self.plan.crtc, software, state);
        if let Some(p) = &mut self.pointer.plane {
            p.place(req, target, &state.pointer.cursor)?;
        }

        let seq = state.clock.seq + 1;
        let reused =
            self.modeset && link_reused(self.watchdog, (&self.plan, &self.blobs), req, state, seq);

        if self.modeset && !reused {
            match hdr_test_only(&mut self.power, &self.plan, state, req) {
                HdrProbe::Accepted => {}
                HdrProbe::Woke => return self.abort_probe_wake(state),
                HdrProbe::Rejected(reason) => return self.abort_probe_sdr(state, &reason),
            }
        }

        Self::note_cursor_path(state, seq, self.pointer.plane.is_some(), (software, vulkan));
        let mut commit = |request: &drm::AtomicRequest, state: &mut State| {
            let parts = (
                self.watchdog,
                &mut self.restore_color,
                &self.plan,
                self.company,
            );
            commit_atomic(parts, state, request, (seq, reused))
        };

        let result = if self.modeset {
            if self.flip_mode == super::FlipMode::Async {
                self.flip_mode = super::FlipMode::Vsync;
            }
            commit(req, state)
        } else {
            self.retry_flip.submit(
                &mut self.flip_mode,
                seq,
                state.direct.async_flip && !enabled,
                |flags, seq| req.commit(flags, seq),
            )
        };

        let committed = result.is_ok() && !self.retry_flip.pending();
        self.clips.committed(&self.plan.card, committed);
        if let Some(p) = &mut self.pointer.plane {
            p.committed(committed, self.modeset);
        }
        if let Some(color) = &mut self.crtc_color {
            color.committed(state, committed);
        }
        if !committed
            && !self.modeset
            && changed
            && let Some(prop) = &self.vrr.property
        {
            let _ = req.set(self.plan.crtc, prop, self.vrr.enabled.into());
        }

        if self.retry_flip.defers(self.modeset, result.is_err()) {
            self.repaint_after_flip(state, &result)?;
            return Ok(Drawn::Settled);
        }

        state.clock.seq = seq;
        frame_trace::present_mode(
            seq,
            state,
            &self.plan.vrr,
            self.modeset,
            &self.flip_mode,
            enabled,
        );

        if let Err(e) = result
            && let Some(drawn) =
                self.handle_commit_error(state, (seq, reused), initial.as_mut(), e)?
        {
            return Ok(drawn);
        }

        let lit = self.modeset;
        self.finish_frame(state, (enabled, changed), gpu);
        Ok(if lit { Drawn::Lit } else { Drawn::Settled })
    }

    /// `None` when the frame went out after all.
    fn handle_commit_error(
        &mut self,
        state: &mut State,
        (seq, reused): (u64, bool),
        initial: Option<&mut drm::AtomicRequest>,
        error: std::io::Error,
    ) -> Result<Option<Drawn>> {
        if self.modeset && super::power::wake_refused(&mut self.power, &self.plan, state, &error) {
            self.arm_wake_retry()?;
            return Ok(Some(Drawn::Settled));
        }
        if self.put_off(state, &error)? {
            return Ok(Some(Drawn::Settled));
        }
        if !self.modeset {
            return Err(super::flip::rejected(state, error));
        }
        if state.render.output_color.is_some() {
            return self
                .fall_back_to_sdr(state, &format!("modeset rejected ({error})"))
                .map(Some);
        }
        match self.recover_modeset_cursor(state, (seq, reused), initial.unwrap(), error) {
            Err(error) if self.returning.waits() => {
                stilra_log::event!(
                    self.returning.warn_level(),
                    "kms",
                    "the returned display refused its first frame: {error}"
                );
                Ok(Some(Drawn::Refused))
            }
            result => result.map(|()| None),
        }
    }

    fn recover_modeset_cursor(
        &mut self,
        state: &mut State,
        (seq, reused): (u64, bool),
        req: &mut drm::AtomicRequest,
        error: std::io::Error,
    ) -> Result<()> {
        let Some(p) = self.pointer.plane.take() else {
            return Err(error.into());
        };
        stilra_log::event!(
            self.returning.warn_level(),
            "kms",
            "cursor plane rejected ({error}); using software cursor"
        );
        let paint = (&mut self.buffers, self.next, self.pointer.rect, &self.plan);
        software_cursor(&p, [req, &mut self.initial], state, paint)?;
        let fb = self.buffers[self.next].fb_id();
        req.set(self.plan.plane, &self.fb, fb.into())?;
        let parts = (
            self.watchdog,
            &mut self.restore_color,
            &self.plan,
            self.company,
        );
        commit_atomic(parts, state, req, (seq, reused))?;
        self.buffers[self.next ^ 1].damage.fill();
        Ok(())
    }

    fn abort_probe_wake(&mut self, state: &mut State) -> Result<Drawn> {
        if let Some(p) = &mut self.pointer.plane {
            p.committed(false, true);
        }
        self.commit_crtc_color(state, false);
        self.arm_wake_retry()?;
        Ok(Drawn::Settled)
    }

    fn abort_probe_sdr(&mut self, state: &mut State, reason: &str) -> Result<Drawn> {
        if let Some(p) = &mut self.pointer.plane {
            p.committed(false, true);
        }
        self.commit_crtc_color(state, false);
        self.fall_back_to_sdr(state, reason)
    }
}

enum HdrProbe {
    Accepted,
    Woke,
    Rejected(String),
}

/// Asks the driver about the HDR modeset first: a refusal picks SDR before any
/// frame of the failed configuration is committed.
fn hdr_test_only(
    power: &mut Power,
    plan: &Plan,
    state: &mut State,
    req: &drm::AtomicRequest,
) -> HdrProbe {
    if plan.color.hdr.is_none() || state.render.output_color.is_none() {
        return HdrProbe::Accepted;
    }

    match req.commit(drm::TEST_ONLY | drm::ALLOW_MODESET, 0) {
        Ok(()) => HdrProbe::Accepted,
        Err(e) if super::power::wake_refused(power, plan, state, &e) => HdrProbe::Woke,
        Err(e) => HdrProbe::Rejected(format!("TEST_ONLY check rejected ({e})")),
    }
}

/// The driver refused the cursor plane: both requests detach it and the frame
/// is painted again with the cursor in software.
fn software_cursor(
    plane: &CursorPlane,
    requests: [&mut drm::AtomicRequest; 2],
    state: &mut State,
    (buffers, next, cursor, plan): (&mut [Buffer; 2], usize, Rect, &Plan),
) -> Result<()> {
    detach_cursor_plane(plane, requests)?;
    state.direct.target = |_| PresentPath::Compose;
    state.prepare_present();
    state.dirty.add(state.drawn_area());
    buffers[next].damage.fill();
    paint_dumb(
        buffers,
        next,
        cursor,
        state,
        (plan, true, &mut Clips::default()),
    )?;

    Ok(())
}
