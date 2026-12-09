use crate::backend::kms::{FlipMode, Session, frame_trace, pacing, plan::Result, timing};
use crate::state::State;
use stilra_sys::drm;

impl Session<'_> {
    /// Whether moving the cursor plane alone shows this frame: the scene is unchanged,
    /// every swapchain image is current and the shown frame is a GPU frame that needs
    /// neither the cursor, HDR output stage, banner nor a capture composed into it.
    pub(super) fn cursor_only(&self, s: &State, variable: bool) -> bool {
        let Some(plane) = &self.cursor_plane else {
            return false;
        };

        self.cursor_moved
            && s.dirty.is_empty()
            && self.shown_gpu
            && !self.scanned_out
            && !self.modeset
            && !variable
            && self.flip_mode == FlipMode::Vsync
            && !pacing::may_tear(s)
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
    pub(super) fn commit_cursor(&mut self, s: &mut State) -> Result<bool> {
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
        timing::submit(s);
        self.pending = Some(seq);
        self.cursor_flip = Some(seq);

        Ok(true)
    }
}
