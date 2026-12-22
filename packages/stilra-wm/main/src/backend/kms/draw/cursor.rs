use crate::backend::kms::cursor::{ColorFacts, Target};
use crate::backend::kms::{FlipMode, Head, frame_trace, pacing, plan::Result, timing};
use crate::profile::motion::{self, Refusal};
use crate::state::State;
use stilra_sys_display::drm;

impl Head<'_> {
    /// The initial request attaches the cursor plane with the built-in arrow: `place`
    /// must detach it again when the frame draws the pointer itself.
    pub(super) fn reattached_cursor_plane(
        plane: &mut Option<crate::backend::kms::cursor::CursorPlane>,
    ) {
        if let Some(plane) = plane {
            plane.visible = true;
        }
    }

    /// Whether moving the cursor plane alone shows this frame: the scene is unchanged,
    /// the currently shown swapchain image is current and the shown frame is a GPU frame
    /// that needs neither the cursor, HDR output stage nor a capture composed into it.
    pub(super) fn cursor_only(&self, s: &State, variable: bool) -> bool {
        let only = self.cursor_refusal(s, variable).is_none();

        if only && variable && crate::render::planes::hardware_unverified() {
            stilra_sys::opt_active!("vrr-cursor-only");
        }

        only
    }

    /// The first reason moving the plane alone cannot show this frame.
    pub(super) fn cursor_refusal(&self, state: &State, variable: bool) -> Option<Refusal> {
        let Some(plane) = &self.pointer.plane else {
            return Some(Refusal::NoPlane);
        };

        let cursor_size = (plane.images.size().0 as i32, plane.images.size().1 as i32);
        let cursor_rect = state.kms_cursor_rect(cursor_size);
        let cursor_refused = state.direct.planes.as_ref().is_some_and(|planner| {
            planner.cursor_refused_for(state.pointer.cursor.generation(), cursor_rect)
        });

        [
            (!self.pointer.moved, Refusal::NotMoved),
            (!state.dirty.is_empty(), Refusal::Dirty),
            (!self.shown.gpu, Refusal::NotGpuFrame),
            (self.shown.client, Refusal::ScannedOut),
            (self.modeset, Refusal::Modeset),
            (
                variable
                    && !(crate::render::planes::hardware_unverified()
                        // opt-switch: owner=lead since=2026-12-17
                        && stilra_sys::opt!("vrr-cursor-only")),
                Refusal::Variable,
            ),
            (self.flip_mode != FlipMode::Vsync, Refusal::NotVsync),
            (pacing::may_tear(state), Refusal::MayTear),
            (!plane.visible, Refusal::Hidden),
            (!plane.fits(&state.pointer.cursor), Refusal::DoesNotFit),
            (
                state.diagnostics.capture.software_cursor() || cursor_refused,
                Refusal::SoftwareCursor,
            ),
            (state.capture.blocks_direct(), Refusal::Capture),
            (!ColorFacts::allowed(state), Refusal::OutputColor),
            (state.render.sdr_output.is_some(), Refusal::SdrOutput),
            (state.direct.presented.is_some(), Refusal::Presented),
            (state.sync.release.pending(), Refusal::DmaRelease),
            (!state.gpu_shown_clean(), Refusal::ImagesDirty),
        ]
        .into_iter()
        .find_map(|(blocked, reason)| blocked.then_some(reason))
    }

    /// Re-commit the shown framebuffer with only the cursor plane changed: no GPU draw,
    /// swapchain acquire or render fence. `false` leaves the frame to the full path.
    pub(super) fn commit_cursor(&mut self, s: &mut State) -> Result<bool> {
        let Some(plane) = &mut self.pointer.plane else {
            return Ok(false);
        };

        let target = Target::of(self.pointer.rect, self.plan.crtc, false, s);
        let image = s.pointer.cursor.image();
        let sprite = crate::backend::sprite::sprite_rect(target.pointer, image);
        plane
            .images
            .update(image, s.pointer.cursor.generation(), target.color)?;
        plane
            .request
            .set(plane.id, &plane.fb, plane.images.fb().into())?;
        plane
            .request
            .set(plane.id, &plane.crtc, target.crtc.into())?;
        plane.visible = true;
        plane.request.set(plane.id, &plane.x, sprite.x as u64)?;
        plane.request.set(plane.id, &plane.y, sprite.y as u64)?;
        let seq = s.clock.seq + 1;
        self.watchdog.restart();
        let result = frame_trace::atomic(seq, false, || {
            plane
                .request
                .commit(drm::PAGE_FLIP_EVENT | drm::NONBLOCK, seq)
        });
        self.watchdog.restart();
        plane.committed(result.is_ok(), true);

        if result.is_err() {
            return Ok(false);
        }

        s.clock.seq = seq;
        stilra_trace::profile::instant!("frame-cursor-only", [seq, 0, 0, 0]);
        motion::cursor_path(motion::PATH_PLANE);
        frame_trace::planes(seq, false, true);
        self.pace.timing.cursor_only();
        self.pointer.moved = false;
        s.trace_frame(Some(s.outputs[0].id), seq, true);
        timing::submit(s);
        self.pending = Some(seq);
        self.pointer.flip = Some(seq);

        Ok(true)
    }
}
