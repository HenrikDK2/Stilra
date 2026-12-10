//! KMS session glue: builds the plane request each frame and merges it into the commit.
use super::{CardDevice, CursorImage};
use crate::{
    backend::kms::{Session, plan::Result},
    state::State,
};

use stilra_sys_display::drm;

/// Adds the plane request to `out`, after the primary framebuffer was set, so a client
/// framebuffer replaces the composed one.
pub(in crate::backend::kms) fn apply(
    device: Option<&CardDevice>,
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
        // A plane-only request cannot be validated on an inactive CRTC.
        // Use the initial modeset request and its composed buffer first.
        if self.modeset {
            state.kms_software_frame();
            return Ok(false);
        }

        let Some(scanout) = &state.scanout else {
            state.kms_software_frame();
            return Ok(false);
        };

        if self.scanout_device.is_none() {
            let device = CardDevice::new(&self.plan.card, &scanout.planes)?;
            self.scanout_device = Some(device);
        }

        let device = self.scanout_device.as_mut().expect("device created above");
        // A frame that draws the pointer itself (HDR, oversized sprite) must not also
        // plan the plane: its buffer still holds the last plane image, the white arrow.
        let plane = self.cursor_plane.as_ref().filter(|_| !software_cursor);
        let cursor = plane.map(|plane| CursorImage {
            fb: plane.images.fb(),
            rect: state
                .kms_cursor_rect((plane.images.size().0 as i32, plane.images.size().1 as i32)),
        });

        let (client, gpu) = state.kms_compose(device, cursor, software_cursor);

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
