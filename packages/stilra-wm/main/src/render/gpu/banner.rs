//! Config-error and notice banner as a GPU overlay: its premultiplied pixels are one
//! texture blitted above the windows, so a banner needs no CPU frame, readback or
//! software canvas. HDR frames convert it with the rest of the SDR scene.
use super::scene::{area, visible};
use crate::state::State;
use std::io::Result;
use stilra_sys_vulkan::vk::{Format, Paint, Uploads};
use wm_core::layout::Rect;

/// Texture id of the banner; below the cursor sprite, above surface ids.
pub(super) const TEXTURE: u32 = u32::MAX - 6;

#[derive(Default)]
pub(super) struct Texture {
    /// Banner generation the texture holds.
    uploaded: Option<u64>,
}

impl Texture {
    /// The banner shown on this output, unless the session lock hides it.
    pub(super) fn shown(state: &State) -> Option<&crate::overlay::Banner> {
        state
            .overlays
            .banner
            .as_ref()
            .filter(|_| !state.session.lock.locked())
    }

    pub(super) fn upload(&mut self, state: &State, uploads: &mut Uploads<'_>) -> Result<()> {
        let Some(banner) = Self::shown(state) else {
            self.uploaded = None;

            return Ok(());
        };

        let rect = banner.rect;
        let fresh = uploads.texture_as(
            TEXTURE,
            rect.w as u32,
            rect.h as u32,
            !banner.is_opaque(),
            Format::AR24,
        )?;

        if fresh || self.uploaded != Some(banner.generation()) {
            let bounds = Rect::new(0, 0, rect.w, rect.h);
            uploads.write(TEXTURE, area(bounds), banner.bytes(), &[])?;
            self.uploaded = Some(banner.generation());
        }

        Ok(())
    }
}

/// Draws the banner inside `damage`, above windows and below the bell flash.
pub(super) fn draw(state: &State, frame: &mut Paint<'_>, damage: Rect) -> Result<()> {
    let Some(banner) = Texture::shown(state) else {
        return Ok(());
    };

    let clip = banner.rect.clip(damage);

    if !visible(clip) {
        return Ok(());
    }

    frame.blit(TEXTURE, area(banner.rect), area(clip), 1.0)
}
