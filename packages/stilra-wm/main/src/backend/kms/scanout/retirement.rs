//! Framebuffer ownership across runtime replacement of the KMS session.
use super::Scanout;
use crate::backend::kms::{Buffer, cursor::CursorPlane};
use crate::{render::planes::Slot, state::State};
use std::io;
use stilra_sys_display::drm;

#[cfg(feature = "unit-tests")]
mod tests;

/// Kept on State until a replacement modeset succeeds, including across refusals.
#[derive(Default)]
pub(crate) struct Retirement {
    held: Vec<Retired<drm::Card>>,
    buffers: Vec<Owned<([Buffer; 2], Option<CursorPlane>)>>,
}

struct Retired<Card> {
    card: Card,
    crtc: u32,
    framebuffers: Vec<u32>,
}

struct Owned<T> {
    crtc: u32,
    _value: T,
}

fn hold_owned<T>(held: &mut Vec<Owned<T>>, crtc: u32, value: T) {
    held.push(Owned {
        crtc,
        _value: value,
    });
}

fn owned_modeset<T>(held: &mut Vec<Owned<T>>, crtc: u32, result: &io::Result<()>) {
    if result.is_ok() {
        held.retain(|owned| owned.crtc != crtc);
    }
}

fn hold<Card>(held: &mut Vec<Retired<Card>>, card: Card, scanout: Box<Scanout>) {
    let crtc = scanout.crtc;
    let framebuffers = scanout.into_framebuffers();

    if !framebuffers.is_empty() {
        held.push(Retired {
            card,
            crtc,
            framebuffers,
        });
    }
}

fn modeset<Card>(
    held: &mut Vec<Retired<Card>>,
    crtc: u32,
    result: &io::Result<()>,
    mut remove: impl FnMut(&Card, u32),
) {
    if result.is_err() {
        return;
    }

    held.retain(|retired| {
        if retired.crtc != crtc {
            return true;
        }

        for &fb in &retired.framebuffers {
            remove(&retired.card, fb);
        }
        false
    });
}

fn clear_held<Card>(held: &mut Vec<Retired<Card>>, mut remove: impl FnMut(&Card, u32)) {
    for retired in held.drain(..) {
        for fb in retired.framebuffers {
            remove(&retired.card, fb);
        }
    }
}

impl Retirement {
    /// Nothing shows them any more.
    pub(in crate::backend::kms) fn free(&mut self) {
        clear_held(&mut self.held, |card, fb| {
            let _ = card.remove_fb(fb);
        });
        self.buffers.clear();
    }
}

impl Scanout {
    /// Every framebuffer it made, shown or not.
    pub(in crate::backend::kms) fn into_framebuffers(self) -> Vec<u32> {
        let Self { imports, gpu, .. } = self;

        imports
            .into_framebuffers()
            .chain(gpu.into_framebuffers())
            .collect()
    }
}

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
