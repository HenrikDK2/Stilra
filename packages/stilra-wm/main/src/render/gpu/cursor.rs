//! Pointer sprite of HDR outputs. It never touches the SDR canvas or the light: after
//! captures copied the frame, DISPLAY blends it over the frame's SDR codes in signal
//! space and converts the blend through the frame transform (or over HDR content
//! code by code), as the CPU path does, so it looks as it does in SDR mode. Moving
//! the pointer damages the old and new sprite rectangles, and while a capture reads
//! the frame the sprite rectangle is damaged every frame, so ENCODE rewrites it
//! without the sprite before the copy.
use super::scene::{area, visible};
use crate::render::sprite::sdr_under;
use crate::state::State;
use std::io::Result;
use stilra_sys_vulkan::vk::{Area, Format, Shown, Uploads};
use wm_core::layout::Rect;
use wm_core::sprite::sprite_rect;

pub(super) use wm_scanout_model::views::Sprite;

/// Texture id of the sprite; below the overview chrome, above surface ids.
pub(super) const TEXTURE: u32 = u32::MAX - 5;

/// `WM_TEST_FRAMES_CURSOR`: while this path exists, HDR frame dumps include the pointer,
/// drawn by the GPU light pass, as on a plane-less KMS output.
pub(super) fn frames_cursor() -> bool {
    #[cfg(feature = "testing")]
    if super::emulated::FRAMES_CURSOR.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }

    stilra_sys::test_var!("WM_TEST_FRAMES_CURSOR")
        .is_some_and(|path| std::path::Path::new(&path).exists())
}

/// Drawing a [`Sprite`] from compositor state.
pub(super) trait SpriteFrame {
    /// Decides whether this frame's light pass draws the pointer and damages the
    /// rectangles a moved, replaced or hidden sprite touches.
    fn sync(&mut self, state: &mut State, enabled: bool);

    fn upload(&mut self, state: &State, uploads: &mut Uploads<'_>) -> Result<()>;
}

impl SpriteFrame for Sprite {
    fn sync(&mut self, state: &mut State, enabled: bool) {
        state.pointer.cursor.pass = enabled.then(|| {
            let (x, y) = state.pointer.hover.position;

            Rect::new(x as i32, y as i32, 1, 1)
        });
        let image = state.pointer.cursor.image();
        let now = state
            .pointer
            .cursor
            .pass
            .map(|pointer| sprite_rect(pointer, image).clip(state.drawn_area()));

        // Whole-frame damage (modeset, scene changes) covers the sprite itself; the
        // sprite redraws whenever it intersects damage, so only its own changes count.
        let changed = now != self.drawn
            || (now.is_some() && self.uploaded != Some(state.pointer.cursor.generation()));

        let redrawn = now.is_some() && state.capture.reads_frame() && !state.dirty.is_empty();

        if changed || redrawn {
            for rect in [self.drawn, now].into_iter().flatten() {
                state.dirty.add(rect);
            }
        }

        self.drawn = now;
    }

    fn upload(&mut self, state: &State, uploads: &mut Uploads<'_>) -> Result<()> {
        if state.pointer.cursor.pass.is_none() {
            self.uploaded = None;

            return Ok(());
        }

        let image = state.pointer.cursor.image();
        let generation = state.pointer.cursor.generation();
        let fresh = uploads.texture_as(TEXTURE, image.width, image.height, true, Format::AR24)?;

        if fresh || self.uploaded != Some(generation) {
            let mut bytes = Vec::with_capacity(image.pixels.len() * 4);
            for pixel in &image.pixels {
                bytes.extend_from_slice(&pixel.to_le_bytes());
            }
            let bounds = Rect::new(0, 0, image.width as i32, image.height as i32);
            uploads.write(TEXTURE, area(bounds), &bytes, &[])?;
            self.uploaded = Some(generation);
        }

        Ok(())
    }
}

/// The sprite's display-only draws inside each of `damage` (ENCODE rewrote those codes
/// without it): over the SDR frame darkened by `veil` in signal space, or over HDR
/// content code by code, as the CPU path blends it.
pub(super) fn shown(state: &State, damage: &[Rect], veil: u8, out: &mut Vec<Shown>) {
    let Some(pointer) = state.pointer.cursor.pass else {
        return;
    };

    let sprite = sprite_rect(pointer, state.pointer.cursor.image());
    let over_codes = !sdr_under(state, sprite.clip(state.drawn_area()));

    for &damage in damage {
        let clip = sprite.clip(damage);

        if visible(clip) {
            out.push(Shown::Sprite {
                texture: TEXTURE,
                viewport: area(sprite),
                clip: area(clip),
                veil,
                over_codes,
            });
        }
    }
}

/// The sprite's display-only blits on an SDR output, inside each damage rect: over the
/// shaded frame and unveiled, hidden on a blanked output, as dumb buffers drew it.
pub(super) fn sdr_sprites(state: &State) -> Vec<(u32, Area, Area)> {
    let Some(pointer) = state.pointer.cursor.pass else {
        return Vec::new();
    };

    if state.veil_areas(pointer).any(|(_, alpha)| alpha == 255) {
        return Vec::new();
    }

    let sprite = sprite_rect(pointer, state.pointer.cursor.image());
    let clips = state
        .dirty
        .iter()
        .map(|damage| sprite.clip(damage.clip(state.drawn_area())));

    clips
        .filter(|clip| visible(*clip))
        .map(|clip| (TEXTURE, area(sprite), area(clip)))
        .collect()
}
