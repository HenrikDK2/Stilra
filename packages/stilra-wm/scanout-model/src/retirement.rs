//! Framebuffer ownership across runtime replacement of the KMS session.
use crate::{buffer::Buffer, cursor::CursorPlane, scanout::Scanout};
use std::io;
use stilra_sys_display::drm;

/// Kept on State until a replacement modeset succeeds, including across refusals.
#[derive(Default)]
pub struct Retirement {
    pub held: Vec<Retired<drm::Card>>,
    pub buffers: Vec<Owned<([Buffer; 2], Option<CursorPlane>)>>,
}

pub struct Retired<Card> {
    pub card: Card,
    pub crtc: u32,
    pub framebuffers: Vec<u32>,
}

pub struct Owned<T> {
    pub crtc: u32,
    pub _value: T,
}

pub fn hold_owned<T>(held: &mut Vec<Owned<T>>, crtc: u32, value: T) {
    held.push(Owned {
        crtc,
        _value: value,
    });
}

pub fn owned_modeset<T>(held: &mut Vec<Owned<T>>, crtc: u32, result: &io::Result<()>) {
    if result.is_ok() {
        held.retain(|owned| owned.crtc != crtc);
    }
}

pub fn hold<Card>(held: &mut Vec<Retired<Card>>, card: Card, scanout: Box<Scanout>) {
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

pub fn modeset<Card>(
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

pub fn clear_held<Card>(held: &mut Vec<Retired<Card>>, mut remove: impl FnMut(&Card, u32)) {
    for retired in held.drain(..) {
        for fb in retired.framebuffers {
            remove(&retired.card, fb);
        }
    }
}

impl Retirement {
    /// Nothing shows them any more.
    pub fn free(&mut self) {
        clear_held(&mut self.held, |card, fb| {
            if let Err(error) = card.remove_fb(fb) {
                stilra_log::warn!("kms", "remove framebuffer {fb}: {error}");
            }
        });
        self.buffers.clear();
    }
}

impl Scanout {
    /// Every framebuffer it made, shown or not.
    pub fn into_framebuffers(self) -> Vec<u32> {
        let Self { imports, gpu, .. } = self;

        imports
            .into_framebuffers()
            .chain(gpu.into_framebuffers())
            .collect()
    }
}
