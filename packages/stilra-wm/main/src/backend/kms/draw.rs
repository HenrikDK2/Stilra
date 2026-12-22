mod cursor;
mod dumb;
pub(super) mod reuse;
mod steps;

use super::damage_clips::Clips;
use dumb::paint_dumb;
use steps::{commit_atomic, detach_cursor_plane, link_reused};
use stilra_sys::event::Poll;
use stilra_sys_display::device::DrmMonitor;
use wm_core::layout::Rect;

use super::{
    Buffer, CursorPlane, Session,
    cursor::Target,
    frame_trace,
    plan::{self, Plan, Result},
    power::Power,
};
use crate::{render::direct::PresentPath, state::State};
use stilra_sys_display::drm;

impl Session<'_> {
    /// The driver refused the HDR modeset: the connector and the plan become SDR
    /// with `reason`, and the frame is drawn again. Only for an HDR output.
    fn fall_back_to_sdr(&mut self, state: &mut State, reason: &str) -> Result<()> {
        let tuning = state.render.output_color.take().map(|color| color.tuning);
        stilra_log::event!(
            self.wait.warn_level(),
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
    ) -> Result<()> {
        state.set_output_color(Default::default());
        if let Some(tuning) = tuning {
            crate::render::sdr_output::configure(state, &tuning);
        }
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

        let sdr = super::Buffer::pair(&self.plan, super::plan::FORMAT)?;
        let old_buffers = std::mem::replace(&mut self.buffers, sdr);
        self.draw(state, None)?;

        drop(old_buffers);

        Ok(())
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
            self.cursor_moved = true;
        }

        self.retry_repaint(state)
    }

    pub fn draw(
        &mut self,
        state: &mut State,
        input: Option<&mut wayland_server::Display<State>>,
    ) -> Result<()> {
        let Some((enabled, changed)) = self.frame_gate(state)? else {
            return Ok(());
        };
        self.clips.begin();
        let Some((gpu, vulkan, software)) = self.compose_or_wait(state, input, enabled)? else {
            return Ok(());
        };

        let b = &mut self.buffers[self.next];

        let mut initial = None;

        let req = if self.modeset {
            let mut req = super::prepared::initial_request(&self.plan, &self.initial)?;
            super::power::retrain(&self.power, &self.plan, &mut req)?;
            Self::reattached_cursor_plane(&mut self.cursor_plane);
            initial.insert(req)
        } else {
            &mut self.flip
        };
        req.set(self.plan.plane, &self.fb, b.fb_id().into())?;
        super::scanout::apply(self.scanout_device.as_ref(), state, self.modeset, req)?;
        // opt-switch: owner=lead since=2026-12-17
        let primary = (self.plan.plane, state.bounds());
        self.clips
            .attach(&self.plan.card, primary, req, self.modeset)?;

        if let Some(prop) = &self.vrr {
            req.set(self.plan.crtc, prop, enabled.into())?
        }

        if let Some(p) = &mut self.cursor_plane {
            p.place(
                req,
                Target::of(self.cursor, self.plan.crtc, software, state),
                &state.pointer.cursor,
            )?;
        }

        let seq = state.clock.seq + 1;
        let reused =
            self.modeset && link_reused(self.watchdog, (&self.plan, &self.blobs), req, state, seq);

        if self.modeset && !reused {
            let wake = (&mut self.power, &mut self.uevents);
            match hdr_test_only(wake, self.poll, &self.plan, state, req) {
                HdrProbe::Accepted => {}
                HdrProbe::Woke => return self.abort_probe_wake(state),
                HdrProbe::Rejected(reason) => return self.abort_probe_sdr(state, &reason),
            }
        }

        Self::note_cursor_path(state, seq, self.cursor_plane.is_some(), (software, vulkan));
        let mut commit = |request: &drm::AtomicRequest, state: &mut State| {
            let parts = (self.watchdog, &mut self.restore_color, &self.plan);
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
        if let Some(p) = &mut self.cursor_plane {
            p.committed(committed, self.modeset);
        }
        if let Some(color) = &mut self.crtc_color {
            color.committed(state, committed);
        }
        if !committed
            && !self.modeset
            && changed
            && let Some(prop) = &self.vrr
        {
            let _ = req.set(self.plan.crtc, prop, self.enabled.into());
        }

        if self.retry_flip.defers(self.modeset, result.is_err()) {
            return self.repaint_after_flip(state, &result);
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
            && self.handle_commit_error(state, (seq, reused), initial.as_mut(), e)?
        {
            return Ok(());
        }

        self.finish_frame(state, (enabled, changed), gpu)?;
        Ok(())
    }

    fn handle_commit_error(
        &mut self,
        state: &mut State,
        (seq, reused): (u64, bool),
        initial: Option<&mut drm::AtomicRequest>,
        error: std::io::Error,
    ) -> Result<bool> {
        let wake = (&mut self.power, &mut self.uevents);
        if self.modeset && super::power::wake_refused(wake, self.poll, &self.plan, state, &error) {
            self.arm_wake_retry()?;
            return Ok(true);
        }
        if !self.modeset {
            return Err(super::flip::rejected(state, error));
        }
        if state.render.output_color.is_some() {
            self.fall_back_to_sdr(state, &format!("modeset rejected ({error})"))?;
            return Ok(true);
        }
        match self.recover_modeset_cursor(state, (seq, reused), initial.unwrap(), error) {
            Err(error) if self.wait.returning() => {
                stilra_log::event!(
                    self.wait.warn_level(),
                    "kms",
                    "the returned display refused its first frame: {error}"
                );
                self.wait_after_refusal(state)?;
                Ok(true)
            }
            result => result.map(|()| false),
        }
    }

    fn recover_modeset_cursor(
        &mut self,
        state: &mut State,
        (seq, reused): (u64, bool),
        req: &mut drm::AtomicRequest,
        error: std::io::Error,
    ) -> Result<()> {
        let Some(p) = self.cursor_plane.take() else {
            return Err(error.into());
        };
        stilra_log::event!(
            self.wait.warn_level(),
            "kms",
            "cursor plane rejected ({error}); using software cursor"
        );
        let paint = (&mut self.buffers, self.next, self.cursor, &self.plan);
        software_cursor(&p, [req, &mut self.initial], state, paint)?;
        let fb = self.buffers[self.next].fb_id();
        req.set(self.plan.plane, &self.fb, fb.into())?;
        let parts = (self.watchdog, &mut self.restore_color, &self.plan);
        commit_atomic(parts, state, req, (seq, reused))?;
        self.buffers[self.next ^ 1].damage.add(state.bounds());
        Ok(())
    }

    fn abort_probe_wake(&mut self, state: &mut State) -> Result<()> {
        if let Some(p) = &mut self.cursor_plane {
            p.committed(false, true);
        }
        self.commit_crtc_color(state, false);
        self.arm_wake_retry()?;
        Ok(())
    }

    fn abort_probe_sdr(&mut self, state: &mut State, reason: &str) -> Result<()> {
        if let Some(p) = &mut self.cursor_plane {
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
    wake: (&mut Power, &mut Option<DrmMonitor>),
    poll: &Poll,
    plan: &Plan,
    state: &mut State,
    req: &drm::AtomicRequest,
) -> HdrProbe {
    if plan.color.hdr.is_none() || state.render.output_color.is_none() {
        return HdrProbe::Accepted;
    }

    match req.commit(drm::TEST_ONLY | drm::ALLOW_MODESET, 0) {
        Ok(()) => HdrProbe::Accepted,
        Err(e) if super::power::wake_refused(wake, poll, plan, state, &e) => HdrProbe::Woke,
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
    state.dirty.add(state.bounds());
    buffers[next].damage.add(state.bounds());
    paint_dumb(
        buffers,
        next,
        cursor,
        state,
        (plan, true, &mut Clips::default()),
    )?;

    Ok(())
}
