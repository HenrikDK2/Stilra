//! Framebuffer ownership across runtime replacement of the KMS session.
use crate::backend::kms::{Buffer, cursor::CursorPlane};
use crate::{render::planes::Slot, state::State};
use std::io;
use stilra_sys_display::drm;
use wm_scanout_model::retirement::{hold, hold_owned, modeset, owned_modeset};
#[cfg(feature = "unit-tests")]
use {
    super::Scanout,
    wm_scanout_model::retirement::{Retired, clear_held},
};

#[cfg(feature = "unit-tests")]
mod tests;

impl State {
    /// The overlay planes the monitor at hand can use.
    pub(in crate::backend::kms) fn overlay_planes(&self) -> Vec<u32> {
        let planes = self
            .direct
            .scanout
            .iter()
            .flat_map(|scanout| &scanout.planes);

        planes
            .filter(|plane| matches!(plane.slot, Slot::Overlay(_)))
            .map(|plane| plane.id)
            .collect()
    }

    pub(in crate::backend::kms) fn retire_scanout(&mut self, card: &drm::Card) {
        if let Some(scanout) = self.direct.scanout.take() {
            hold(&mut self.direct.retirement.held, card.clone(), scanout);
        }
    }

    /// Removes every framebuffer owned by `state.direct.scanout` and any pending retirements
    /// on VT pause, so `drm_file` does not leak imported KMS FBs across pauses.
    pub(in crate::backend::kms) fn clear_scanout(&mut self, card: &drm::Card) {
        self.retire_scanout(card);
        self.direct.retirement.free();
    }

    /// These allocations already own their FB IDs; retain their RAII owners intact.
    pub(in crate::backend::kms) fn retire_buffers(
        &mut self,
        crtc: u32,
        buffers: [Buffer; 2],
        cursor: Option<CursorPlane>,
    ) {
        hold_owned(&mut self.direct.retirement.buffers, crtc, (buffers, cursor));
    }

    /// Only a blocking initial modeset may call this, never TEST_ONLY or a page flip.
    pub(in crate::backend::kms) fn scanout_modeset(&mut self, crtc: u32, result: &io::Result<()>) {
        // Devices keeps one DRM device for the process; removal ends the session.
        // Keep the source Card because HDR candidates duplicate its file description.
        modeset(
            &mut self.direct.retirement.held,
            crtc,
            result,
            |card, fb| {
                let _ = card.remove_fb(fb);
            },
        );
        owned_modeset(&mut self.direct.retirement.buffers, crtc, result);
    }
}
