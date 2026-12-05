//! KMS session glue: builds the plane request each frame and merges it into the commit.
use super::{CardDevice, CursorImage};
use crate::{
    backend::kms::{Session, plan::Result},
    state::State,
};

use stilra_sys::drm;
use wm_core::layout::Rect;

/// Adds the plane request to `out`, after the primary framebuffer was set, so a client
/// framebuffer replaces the composed one.
pub(in crate::backend::kms) fn apply(
    device: Option<&CardDevice<'_>>,
    state: &State,
    out: &mut drm::AtomicRequest,
) -> Result<()> {
    if let (Some(scanout), Some(device)) = (&state.scanout, device) {
        device.apply(scanout.request(), out)?;
    }

    Ok(())
}

impl Session<'_> {
    /// Plans this frame's planes. While a client buffer is on the primary plane nothing
    /// is composed; the first composed frame after it repaints the whole output.
    pub(in crate::backend::kms) fn scan_out(
        &mut self,
        state: &mut State,
        software_cursor: bool,
    ) -> Result<bool> {
        let Some(scanout) = &state.scanout else {
            return Ok(false);
        };

        if self.scanout_device.is_none() {
            let device = CardDevice::new(&self.plan.card, &scanout.planes)?;
            self.scanout_device = Some(device);
        }

        let device = self.scanout_device.as_mut().expect("device created above");
        let hotspot = state.cursor.image().hotspot;
        let cursor = self.cursor_plane.as_ref().map(|plane| CursorImage {
            fb: plane.images.fb(),
            rect: Rect::new(
                self.cursor.x - hotspot.0 as i32,
                self.cursor.y - hotspot.1 as i32,
                plane.images.size().0 as i32,
                plane.images.size().1 as i32,
            ),
        });

        // A plane-only TEST_ONLY cannot validate a target on an inactive CRTC.
        // Establish the mode with the dumb buffer first.
        let (client, gpu) = state.kms_compose(device, cursor, software_cursor || self.modeset);

        if client {
            // The composed buffers are hidden; leaving scanout repaints them in full.
            state.dirty.clear();

            for buffer in &mut self.buffers {
                buffer.damage.clear();
            }
        } else if self.scanned_out && !gpu {
            state.dirty.add(state.bounds());

            for buffer in &mut self.buffers {
                buffer.damage.add(state.bounds());
            }
        }

        self.scanned_out = client;

        Ok(gpu)
    }

    /// A page flip completed: framebuffers the old frame showed may be freed.
    pub(in crate::backend::kms) fn scanout_flipped(&mut self, state: &mut State) {
        if let (Some(scanout), Some(device)) = (&mut state.scanout, &mut self.scanout_device) {
            scanout.flipped(device);
        }
    }
}
