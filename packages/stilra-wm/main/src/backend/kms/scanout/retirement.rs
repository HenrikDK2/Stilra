//! Framebuffer ownership across runtime replacement of the KMS session.
use crate::backend::kms::Buffer;
use crate::backend::kms::cursor::CursorPlane;
use crate::render::planes::Slot;
#[cfg(feature = "unit-tests")]
use crate::scanout::Scanout;
use crate::state::State;
use std::io;
use stilra_sys_display::drm;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::retirement::Retired;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::retirement::clear_held;
use wm_scanout_model::retirement::{hold, hold_owned, modeset, owned_modeset};

#[cfg(feature = "unit-tests")]
mod tests;

/// The overlay planes the monitor at hand can use.
pub(in crate::backend::kms) fn overlay_planes(state: &State) -> Vec<u32> {
    let planes = state
        .direct
        .scanout
        .iter()
        .flat_map(|scanout| &scanout.planes);

    planes
        .filter(|plane| matches!(plane.slot, Slot::Overlay(_)))
        .map(|plane| plane.id)
        .collect()
}

pub(in crate::backend::kms) fn retire_scanout(state: &mut State, card: &drm::Card) {
    if let Some(scanout) = state.direct.scanout.take() {
        hold(&mut state.direct.retirement.held, card.clone(), scanout);
    }
}

/// Removes every framebuffer owned by `state.direct.scanout` and any pending retirements
/// on VT pause, so `drm_file` does not leak imported KMS FBs across pauses.
pub(in crate::backend::kms) fn clear_scanout(state: &mut State, card: &drm::Card) {
    retire_scanout(state, card);
    state.direct.retirement.free();
}

/// These allocations already own their FB IDs; retain their RAII owners intact.
pub(in crate::backend::kms) fn retire_buffers(
    state: &mut State,
    crtc: u32,
    buffers: [Buffer; 2],
    cursor: Option<CursorPlane>,
) {
    hold_owned(
        &mut state.direct.retirement.buffers,
        crtc,
        (buffers, cursor),
    );
}

/// Only a blocking initial modeset may call this, never TEST_ONLY or a page flip.
pub(in crate::backend::kms) fn scanout_modeset(
    state: &mut State,
    crtc: u32,
    result: &io::Result<()>,
) {
    // Devices keeps one DRM device for the process; removal ends the session.
    // Keep the source Card because HDR candidates duplicate its file description.
    modeset(
        &mut state.direct.retirement.held,
        crtc,
        result,
        |card, fb| {
            let _ = card.remove_fb(fb);
        },
    );
    owned_modeset(&mut state.direct.retirement.buffers, crtc, result);
}
