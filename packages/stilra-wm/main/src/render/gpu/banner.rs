//! Config-error and notice banner as a GPU overlay: its premultiplied pixels are one
//! texture blitted above the windows, so a banner needs no CPU frame, readback or
//! software canvas. HDR frames convert it with the rest of the SDR scene.
use super::scene::{area, visible};
use crate::state::State;
use std::io::Result;
use stilra_sys_vulkan::vk::{Paint, Uploads};
use wm_core::layout::Rect;
pub(super) use wm_gpu_model::banner::{TEXTURE, Texture};

/// The banner shown on this output, unless the session lock hides it.
pub(super) fn shown(state: &State) -> Option<&crate::overlay::Banner> {
    state
        .overlays
        .banner
        .as_ref()
        .filter(|_| !state.session.lock.locked())
}

/// Draws the banner inside `damage`, above windows and below the bell flash.
pub(super) fn draw(state: &State, frame: &mut Paint<'_>, damage: Rect) -> Result<()> {
    let Some(banner) = shown(state) else {
        return Ok(());
    };

    let clip = banner.rect.clip(damage);

    if !visible(clip) {
        return Ok(());
    }

    frame.blit(TEXTURE, area(banner.rect), area(clip), 1.0)
}

#[inline]
pub(super) fn upload(
    texture: &mut Texture,
    state: &State,
    uploads: &mut Uploads<'_>,
) -> Result<()> {
    texture.upload(shown(state), uploads)
}
