mod cursor;
mod dumb;
pub(super) mod reuse;
mod steps;

use dumb::paint_dumb;
use steps::{commit_atomic, detach_cursor_plane, link_reused};

use super::{
    Session,
    cursor::Target,
    frame_trace,
    plan::{self, Result},
};
use crate::{render::direct::PresentPath, state::State};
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

        let sdr = super::Buffer::pair(&self.plan, super::plan::FORMAT)?;
        let old_buffers = std::mem::replace(&mut self.buffers, sdr);
        self.draw(state, None)?;

        drop(old_buffers);

        Ok(())
    }

    pub fn draw(
        &mut self,
        s: &mut State,
        input: Option<&mut wayland_server::Display<State>>,
    ) -> Result<()> {
        let Some((enabled, changed)) = self.frame_gate(s)? else {
            return Ok(());
        };
        let (gpu, vulkan, software) = self.compose_frame(s, input, enabled)?;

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
        req.set(self.plan.plane, &self.fb, b.fb_id().into())?;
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
        let reused =
            self.modeset && link_reused(self.watchdog, (&self.plan, &self.blobs), req, s, seq);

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

        Self::note_cursor_path(s, seq, self.cursor_plane.is_some(), (software, vulkan));
        let mut commit = |request: &drm::AtomicRequest, state: &mut State| {
            let parts = (self.watchdog, &mut self.restore_color, &self.plan);
            commit_atomic(parts, state, request, (seq, reused))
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
            detach_cursor_plane(&p, [req, &mut self.initial])?;
            s.direct_target = |_| PresentPath::Compose;
            s.prepare_present();
            s.dirty.add(s.bounds());
            self.buffers[self.next].damage.add(s.bounds());
            paint_dumb(
                &mut self.buffers,
                self.next,
                self.cursor,
                s,
                (&self.plan, true),
            )?;
            let fb = self.buffers[self.next].fb_id();
            req.set(self.plan.plane, &self.fb, fb.into())?;
            commit(req, s)?;
            self.buffers[self.next ^ 1].damage.add(s.bounds());
        }

        self.finish_frame(s, (enabled, changed), gpu)?;
        Ok(())
    }
}
