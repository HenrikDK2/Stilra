//! Cursor images and properties of the KMS cursor plane.
//!
//! The plane alternates between two buffers of the device cursor size
//! (`DRM_CAP_CURSOR_WIDTH` x `DRM_CAP_CURSOR_HEIGHT`, 64x64 when the driver
//! reports none): a shape change writes the hidden one and the next flip shows
//! it. Pointer motion only moves the plane. An image larger than the buffers
//! leaves the plane; the software cursor draws it until a smaller one shows.
use crate::buffer::OwnedFramebuffer;

mod plane;
mod sprite;

pub use plane::{
    CursorPlane, FlipState, Target, commit_plane_visibility, cursor_only_frame, plane,
};
pub use sprite::{PROBES, encode_sprite, probes};
use stilra_sys_display::drm;
use wm_input::cursor_theme::Image;
use wm_kms_plan::plan::Result;
use wm_view_model::output_color::OutputColor;

/// Plane buffer size when the driver reports no cursor capability.
pub const LEGACY_SIZE: (u32, u32) = (64, 64);

/// Maximum cursor plane side accepted from `DRM_CAP_CURSOR_*`.
pub const MAX_CURSOR_SIZE: u64 = 1024;

pub struct CursorImages {
    pub size: (u32, u32),
    pub fbs: [OwnedFramebuffer; 2],
    pub maps: [drm::DumbMapping<'static>; 2],
    pub pitch: usize,
    pub flip: FlipState,
    pub row: Vec<u8>,
}

impl CursorImages {
    /// Both plane buffers of `size`, the first showing `image`.
    pub fn new(card: &drm::Card, size: (u32, u32), image: &Image) -> Result<Self> {
        let (first, pitch) = plane_buffer(card, size)?;
        let (second, second_pitch) = plane_buffer(card, size)?;
        if second_pitch != pitch {
            return Err("cursor plane buffers have mismatched pitch".into());
        }

        let mut images = Self {
            size,
            fbs: [first.0, second.0],
            maps: [first.1, second.1],
            pitch,
            flip: FlipState::default(),
            row: vec![0; size.0 as usize * 4],
        };

        images.write(0, image, None)?;

        Ok(images)
    }

    /// Framebuffer the plane shows.
    pub fn fb(&self) -> u32 {
        self.fbs[self.flip.shown].id
    }

    /// Plane buffer size in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Whether the plane can show `image` whole.
    pub fn fits(&self, image: &Image) -> bool {
        image.width <= self.size.0 && image.height <= self.size.1
    }

    /// Write `image` to the hidden buffer when `generation` is new or the HDR transform
    /// it was encoded for moved (`color` is `Some` when the sprite is pre-encoded).
    /// Returns the framebuffer ID to present; `committed(true)` promotes it to `shown`.
    pub fn update(
        &mut self,
        image: &Image,
        generation: u64,
        color: Option<&OutputColor>,
    ) -> Result<u32> {
        let key = color.map(probes);
        let Some(hidden) = self.flip.stage(generation, key) else {
            return Ok(self.fb());
        };

        if let Err(err) = self.write(hidden, image, color) {
            self.flip.committed(false);
            return Err(err);
        }

        Ok(self.fbs[hidden].id)
    }

    /// Promotes the staged buffer after a successful atomic commit, or drops it on failure.
    pub fn committed(&mut self, ok: bool) {
        self.flip.committed(ok);
    }

    pub fn write(
        &mut self,
        index: usize,
        image: &Image,
        color: Option<&OutputColor>,
    ) -> Result<()> {
        let encoded;

        let pixels = match color {
            Some(color) => {
                encoded = encode_sprite(&image.pixels, &|from, to| color.encode(from, to));
                &encoded
            }
            None => &image.pixels,
        };

        let map = &mut self.maps[index];
        let (width, height) = self.size;
        let shown = image.width.min(width) as usize;
        let row = &mut self.row;

        for y in 0..height as usize {
            row.fill(0);

            if y < image.height as usize {
                let start = y * image.width as usize;

                for (bytes, pixel) in row
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(&pixels[start..start + shown])
                {
                    *bytes = pixel.to_le_bytes();
                }
            }

            map.write(y * self.pitch, row)?;
        }

        Ok(())
    }
}

pub fn sanitize_cursor_size(raw: Option<(u64, u64)>) -> (u32, u32) {
    raw.filter(|&(w, h)| (1..=MAX_CURSOR_SIZE).contains(&w) && (1..=MAX_CURSOR_SIZE).contains(&h))
        .map_or(LEGACY_SIZE, |(w, h)| (w as u32, h as u32))
}

pub fn validate_pitch(size: (u32, u32), pitch: u32) -> Result<usize> {
    let min_pitch = usize::try_from(size.0)
        .ok()
        .and_then(|w| w.checked_mul(4))
        .ok_or("cursor width overflow")?;
    let pitch = usize::try_from(pitch).map_err(|_| "cursor pitch overflow")?;
    if pitch < min_pitch {
        return Err("cursor dumb buffer pitch smaller than row width".into());
    }
    let height = usize::try_from(size.1).map_err(|_| "cursor height overflow")?;
    pitch
        .checked_mul(height)
        .ok_or("cursor buffer size overflow")?;
    Ok(pitch)
}

pub fn plane_buffer(
    card: &drm::Card,
    size: (u32, u32),
) -> Result<((OwnedFramebuffer, drm::DumbMapping<'static>), usize)> {
    let dumb = card.create_dumb(size.0, size.1, 32)?;
    let pitch = dumb.pitch();
    let pitch_usize = validate_pitch(size, pitch)?;

    let fb = OwnedFramebuffer::new(
        card,
        drm::Framebuffer {
            width: size.0,
            height: size.1,
            pixel_format: u32::from_le_bytes(*b"AR24"),
            handles: [dumb.handle(), 0, 0, 0],
            pitches: [pitch, 0, 0, 0],
            ..Default::default()
        },
    )?;

    Ok(((fb, dumb.into_mapping()?), pitch_usize))
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
mod tests;
