mod probe;
use probe::{HdrProbe, hdr_test_only, software_cursor};
use wm_gpu_frame::direct::DirectState;
use wm_render::color_announce::ColorState as _;
use wm_render::views::frame::ViewsFrameState as _;
mod cursor;
mod dumb;
mod link;
mod steps;

use dumb::{Repaint, paint_dumb};
use link::reuse_link;
pub use steps::held_by_login;
use steps::{Commit, commit_atomic, detach_cursor_plane};
use wm_kms_scanout::reuse::Link;
use wm_scanout_model::damage_clips::Clips;

use super::cursor::{CursorPlane, target_of};
use super::head::Company;
use super::power::Power;
use super::{frame_trace, head::Head};
use stilra_sys_display::drm;
use wm_gpu_frame::direct::PresentPath;
use wm_kms_plan::plan::{Plan, Result};
use wm_state::State;

/// Puts the previous VRR state back into a request that did not go out.
fn restore_vrr(req: &mut drm::AtomicRequest, crtc: u32, prop: &drm::ScalarProperty, on: bool) {
    if let Err(error) = req.set(crtc, prop, on.into()) {
        stilra_log::warn!("output", "set VRR: {error}");
    }
}

/// What came of a frame.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drawn {
    /// It is queued, or put off, or there was nothing to show.
    Settled,
    /// It turned the display on, at the start or after a wake.
    Lit,
}

impl Head<'_> {
    /// The driver refused the HDR modeset: the connector and the plan become SDR
    /// with `reason`, and the frame is drawn again. Only for an HDR output.
    fn fall_back_to_sdr(&mut self, state: &mut State, reason: &str) -> Result<Drawn> {
        let tuning = wm_color_ops::output_color::stop(state).map(|color| color.tuning);
        stilra_log::event!(
            self.warn_level,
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
        tuning: Option<wm_settings::config::ColorTuning>,
    ) -> Result<Drawn> {
        state.set_output_color(Default::default());
        if let Some(tuning) = tuning {
            wm_color_ops::sdr_output::configure(state, &tuning);
        }

        state.capture.invalidate_frame();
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

        let sdr = wm_compose::mirror_paint::Buffer::pair(&self.plan, wm_kms_plan::plan::FORMAT)?;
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

    pub fn draw_frame(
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
        // opt-switch: owner=lead since=2026-12-17 hw-only
        let primary = (self.plan.plane, state.on_monitor(state.drawn_area()));
        self.clips
            .attach(&self.plan.card, primary, req, self.modeset)?;

        if let Some(prop) = &self.vrr.property {
            req.set(self.plan.crtc, prop, enabled.into())?
        }

        let target = target_of(&self.pointer, self.plan.crtc, software, state);
        if let Some(p) = &mut self.pointer.plane {
            p.place(req, target, &state.pointer.cursor)?;
        }

        let seq = state.clock.seq + 1;
        let parts = (self.watchdog, self.company, self.modeset);
        let link = reuse_link(parts, (&self.plan, &self.blobs), req, state, seq);

        if self.modeset && link == Link::NeedsModeset {
            match hdr_test_only(&mut self.power, &self.plan, state, req) {
                HdrProbe::Accepted => {}
                HdrProbe::Woke => return self.abort_probe_wake(state),
                HdrProbe::Rejected(reason) => return self.abort_probe_sdr(state, &reason),
            }
        }

        Self::note_cursor_path(state, seq, self.pointer.plane.is_some(), (software, vulkan));
        let mut commit = |request: &drm::AtomicRequest, state: &mut State| {
            let commit = Commit {
                watchdog: self.watchdog,
                restore: &mut self.restore_color,
                plan: &self.plan,
                company: self.company,
                flip: (seq, link),
            };
            commit_atomic(commit, state, request)
        };

        let result = if self.modeset {
            if self.flip_mode == wm_scanout_model::flip_mode::FlipMode::Async {
                self.flip_mode = wm_scanout_model::flip_mode::FlipMode::Vsync;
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
            restore_vrr(req, self.plan.crtc, prop, self.vrr.enabled);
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
                self.handle_commit_error(state, (seq, link), initial.as_mut(), e)?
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
        (seq, link): (u64, Link),
        initial: Option<&mut drm::AtomicRequest>,
        error: std::io::Error,
    ) -> Result<Option<Drawn>> {
        // Another monitor's modeset says nothing about this one, not even while it wakes.
        if self.put_off(state, &error)? {
            return Ok(Some(Drawn::Settled));
        }
        if self.modeset && super::power::wake_refused(&mut self.power, &self.plan, state, &error) {
            self.after_wake_refusal()?;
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

        let Some(initial) = initial else {
            return Err(super::flip::rejected(state, error));
        };

        self.recover_modeset_cursor(state, (seq, link), initial, error)?;
        Ok(None)
    }

    fn recover_modeset_cursor(
        &mut self,
        state: &mut State,
        (seq, link): (u64, Link),
        req: &mut drm::AtomicRequest,
        error: std::io::Error,
    ) -> Result<()> {
        let Some(p) = self.pointer.plane.take() else {
            return Err(error.into());
        };
        stilra_log::event!(
            self.warn_level,
            "kms",
            "cursor plane rejected ({error}); using software cursor"
        );
        let repaint = Repaint {
            buffers: &mut self.buffers,
            next: self.next,
            cursor: self.pointer.rect,
            plan: &self.plan,
        };
        software_cursor(&p, [&mut *req, &mut self.initial], state, repaint)?;
        let fb = self.buffers[self.next].fb_id();
        req.set(self.plan.plane, &self.fb, fb.into())?;
        let commit = Commit {
            watchdog: self.watchdog,
            restore: &mut self.restore_color,
            plan: &self.plan,
            company: self.company,
            flip: (seq, link),
        };
        commit_atomic(commit, state, req)?;
        self.buffers[self.next ^ 1].damage.fill();
        Ok(())
    }

    fn abort_probe_wake(&mut self, state: &mut State) -> Result<Drawn> {
        if let Some(p) = &mut self.pointer.plane {
            p.committed(false, true);
        }
        self.commit_crtc_color(state, false);
        self.after_wake_refusal()?;
        Ok(Drawn::Settled)
    }

    /// Tries again later, unless others are lit and this one keeps refusing.
    fn after_wake_refusal(&mut self) -> Result<()> {
        if self.company == Company::Beside && self.power.hopeless() {
            return Err("the monitor does not wake up".into());
        }

        Ok(self.arm_wake_retry()?)
    }

    fn abort_probe_sdr(&mut self, state: &mut State, reason: &str) -> Result<Drawn> {
        if let Some(p) = &mut self.pointer.plane {
            p.committed(false, true);
        }
        self.commit_crtc_color(state, false);
        self.fall_back_to_sdr(state, reason)
    }
}
