//! Pointer sprite of HDR outputs. It never touches the SDR canvas: the light pass
//! draws it over the converted frame through the same transform as SDR content
//! (decode, native gamut, reference white), so it looks as it does in SDR mode and
//! the CPU never composes the frame for it. Moving the pointer damages the old and
//! new sprite rectangles; the light pass redraws them from the canvas first.
use super::scene::{area, visible};
use crate::backend::sprite::sprite_rect;
use crate::state::State;
use std::io::Result;
use stilra_sys::vk::{Format, Light, Uploads};
use wm_core::layout::Rect;

/// Texture id of the sprite; below the overview chrome, above surface ids.
pub(super) const TEXTURE: u32 = u32::MAX - 5;

#[derive(Default)]
pub(super) struct Sprite {
    /// Visible sprite rectangle of the last drawn frame.
    drawn: Option<Rect>,
    /// Cursor generation the texture holds.
    uploaded: Option<u64>,
}

impl Sprite {
    /// Decides whether this frame's light pass draws the pointer and damages the
    /// rectangles a moved, replaced or hidden sprite touches.
    pub(super) fn sync(&mut self, state: &mut State, enabled: bool) {
        state.cursor.pass = enabled.then(|| {
            let (x, y) = state.hover.position;

            Rect::new(x as i32, y as i32, 1, 1)
        });
        let image = state.cursor.image();
        let now = state
            .cursor
            .pass
            .map(|pointer| sprite_rect(pointer, image).clip(state.bounds()));

        // Whole-frame damage (modeset, scene changes) covers the sprite itself; the
        // sprite redraws whenever it intersects damage, so only its own changes count.
        let changed = now != self.drawn
            || (now.is_some() && self.uploaded != Some(state.cursor.generation()));

        if changed {
            for rect in [self.drawn, now].into_iter().flatten() {
                state.dirty.add(rect);
            }
        }

        self.drawn = now;
    }

    pub(super) fn upload(&mut self, state: &State, uploads: &mut Uploads<'_>) -> Result<()> {
        if state.cursor.pass.is_none() {
            self.uploaded = None;

            return Ok(());
        }

        let image = state.cursor.image();
        let generation = state.cursor.generation();
        let fresh = uploads.texture_as(TEXTURE, image.width, image.height, true, Format::AR24)?;

        if fresh || self.uploaded != Some(generation) {
            let bytes: Vec<u8> = image
                .pixels
                .iter()
                .flat_map(|pixel| pixel.to_le_bytes())
                .collect();
            let bounds = Rect::new(0, 0, image.width as i32, image.height as i32);
            uploads.write(TEXTURE, area(bounds), &bytes, &[])?;
            self.uploaded = Some(generation);
        }

        Ok(())
    }
}

/// Draws the sprite inside `damage`, over light the frame transform just wrote.
pub(super) fn draw(
    light: &mut Light<'_>,
    state: &State,
    damage: Rect,
    frame: &stilra_sys::shaders::Color,
) -> Result<()> {
    let Some(pointer) = state.cursor.pass else {
        return Ok(());
    };

    let sprite = sprite_rect(pointer, state.cursor.image());
    let clip = sprite.clip(damage);

    if !visible(clip) {
        return Ok(());
    }

    // Premultiplied texels: the shader un-premultiplies, converts and blends by coverage.
    let mut transform = *frame;
    transform.src_tf &= !super::hdr::OPAQUE;

    light.texture(TEXTURE, area(sprite), area(clip), &transform)
}
