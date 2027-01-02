use crate::cursor::ColorFacts;
use crate::cursor::target_of;
use crate::frame_trace;
use crate::head::Head;
use crate::timing;
use stilra_sys_display::drm;
use wm_compose::gpu_targets::gpu_shown_clean;
use wm_gpu_frame::scanout::fake_cursor::kms_cursor_rect;
use wm_kms_plan::plan::Result;
use wm_ops_base::profile::motion;
use wm_ops_base::profile::motion::Refusal;
use wm_ops_base::trace::TraceState as _;
use wm_render::views::frame::ViewsFrameState as _;
use wm_scanout_model::flip_mode::FlipMode;
use wm_state::State;

impl Head<'_> {
    /// The initial request attaches the cursor plane with the built-in arrow: `place`
    /// must detach it again when the frame draws the pointer itself.
    pub fn reattached_cursor_plane(plane: &mut Option<crate::cursor::CursorPlane>) {
        if let Some(plane) = plane {
            plane.visible = true;
        }
    }

    /// Whether moving the cursor plane alone shows this frame: the scene is unchanged,
    /// the currently shown swapchain image is current and the shown frame is a GPU frame
    /// that needs neither the cursor, HDR output stage nor a capture composed into it.
    pub fn cursor_only(&self, state: &State, variable: bool) -> bool {
        let only = self.cursor_refusal(state, variable).is_none();

        if only && variable && wm_kms_scanout::planes::hardware_unverified() {
            stilra_sys::opt_active!("vrr-cursor-only");
        }

        only
    }

    /// The first reason moving the plane alone cannot show this frame.
    pub fn cursor_refusal(&self, state: &State, variable: bool) -> Option<Refusal> {
        let Some(plane) = &self.pointer.plane else {
            return Some(Refusal::NoPlane);
        };

        let cursor_size = (plane.images.size().0 as i32, plane.images.size().1 as i32);
        let cursor_rect = kms_cursor_rect(state, cursor_size);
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
                    && !(wm_kms_scanout::planes::hardware_unverified()
                        // opt-switch: owner=lead since=2026-12-17 hw-only
                        && stilra_sys::opt!("vrr-cursor-only")),
                Refusal::Variable,
            ),
            (self.flip_mode != FlipMode::Vsync, Refusal::NotVsync),
            (self.may_tear(state, variable), Refusal::MayTear),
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
            (!gpu_shown_clean(state), Refusal::ImagesDirty),
        ]
        .into_iter()
        .find_map(|(blocked, reason)| blocked.then_some(reason))
    }

    /// Re-commit the shown framebuffer with only the cursor plane changed: no GPU draw,
    /// swapchain acquire or render fence. `false` leaves the frame to the full path.
    pub fn commit_cursor(&mut self, state: &mut State) -> Result<bool> {
        let target = target_of(&self.pointer, self.plan.crtc, false, state);
        let Some(plane) = &mut self.pointer.plane else {
            return Ok(false);
        };

        plane.stage_alone(&target, &state.pointer.cursor)?;
        let seq = state.clock.seq + 1;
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

        state.clock.seq = seq;
        stilra_trace::profile::instant!("frame-cursor-only", [seq, 0, 0, 0]);
        motion::cursor_path(motion::PATH_PLANE);
        frame_trace::planes(seq, false, true);
        self.pace.timing.cursor_only();
        self.pointer.moved = false;
        state.trace_frame(Some(state.drawn_output().id), seq, true);
        timing::submit(state, None);
        self.pending = Some(seq);
        self.pointer.flip = Some(seq);

        Ok(true)
    }
}
