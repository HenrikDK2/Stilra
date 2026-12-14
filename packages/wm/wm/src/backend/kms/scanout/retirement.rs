//! Framebuffer ownership across runtime replacement of the KMS session.
use super::Scanout;
use crate::state::State;
use std::io;
use stilra_sys_display::drm;

#[cfg(test)]
#[path = "retirement_tests.rs"]
mod tests;

/// Kept on State so a failed start or rollback cannot discard the old IDs.
#[derive(Default)]
pub(crate) struct Retirement {
    held: Vec<Retired<drm::Card>>,
}

struct Retired<Card> {
    card: Card,
    crtc: u32,
    framebuffers: Vec<u32>,
}

fn hold<Card>(held: &mut Vec<Retired<Card>>, card: Card, scanout: Box<Scanout>) {
    let Scanout {
        imports, gpu, crtc, ..
    } = *scanout;
    let framebuffers: Vec<_> = imports
        .into_framebuffers()
        .chain(gpu.into_framebuffers())
        .collect();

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

impl State {
    pub(in crate::backend::kms) fn retire_scanout(&mut self, card: &drm::Card) {
        if let Some(scanout) = self.scanout.take() {
            hold(&mut self.scanout_retirement.held, card.clone(), scanout);
        }
    }

    /// Only a blocking initial modeset may call this, never TEST_ONLY or a page flip.
    pub(in crate::backend::kms) fn scanout_modeset(&mut self, crtc: u32, result: &io::Result<()>) {
        // Devices keeps one DRM device for the process; removal ends the session.
        // Keep the source Card because HDR candidates duplicate its file description.
        modeset(
            &mut self.scanout_retirement.held,
            crtc,
            result,
            |card, fb| {
                let _ = card.remove_fb(fb);
            },
        );
    }
}
