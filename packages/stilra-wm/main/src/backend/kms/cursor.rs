//! Cursor images for the KMS cursor plane and the software cursor.
//!
//! The plane alternates between two buffers of the device cursor size
//! (`DRM_CAP_CURSOR_WIDTH` x `DRM_CAP_CURSOR_HEIGHT`, 64x64 when the driver
//! reports none): a shape change writes the hidden one and the next flip shows
//! it. Pointer motion only moves the plane. An image larger than the buffers
//! leaves the plane; the software cursor draws it until a smaller one shows.

mod color;
mod flip;
mod plane;

use super::buffer::OwnedFramebuffer;
use super::{Head, plan::Result};
use crate::cursor_theme::Image;
use crate::handlers::cursor_shape::Cursor;
use crate::render::output_color::OutputColor;
pub(super) use color::ColorFacts;
use color::{encode_sprite, probes};
use flip::{FlipState, commit_plane_visibility};
pub(super) use plane::{CursorPlane, Pointer, Target, plane};
use stilra_sys_display::drm;

/// Plane buffer size when the driver reports no cursor capability.
const LEGACY_SIZE: (u32, u32) = (64, 64);
/// Maximum cursor plane side accepted from `DRM_CAP_CURSOR_*`.
const MAX_CURSOR_SIZE: u64 = 1024;

pub(super) struct CursorImages {
    size: (u32, u32),
    fbs: [OwnedFramebuffer; 2],
    maps: [drm::DumbMapping<'static>; 2],
    pitch: usize,
    flip: FlipState,
    row: Vec<u8>,
}

impl CursorImages {
    /// Both plane buffers of `size`, the first showing `image`.
    pub(super) fn new(card: &drm::Card, size: (u32, u32), image: &Image) -> Result<Self> {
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
    pub(super) fn fb(&self) -> u32 {
        self.fbs[self.flip.shown].id
    }

    /// Plane buffer size in pixels.
    pub(super) fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Whether the plane can show `image` whole.
    pub(super) fn fits(&self, image: &Image) -> bool {
        image.width <= self.size.0 && image.height <= self.size.1
    }

    /// Write `image` to the hidden buffer when `generation` is new or the HDR transform
    /// it was encoded for moved (`color` is `Some` when the sprite is pre-encoded).
    /// Returns the framebuffer ID to present; `committed(true)` promotes it to `shown`.
    pub(super) fn update(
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
    pub(super) fn committed(&mut self, ok: bool) {
        self.flip.committed(ok);
    }

    fn write(&mut self, index: usize, image: &Image, color: Option<&OutputColor>) -> Result<()> {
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

impl Head<'_> {
    /// A new cursor image redraws like a pointer move.
    pub(super) fn note_cursor_image(&mut self, cursor: &Cursor) {
        if cursor.generation() != self.pointer.generation {
            self.pointer.generation = cursor.generation();
            self.pointer.moved = true;
        }
    }

    /// Whether the software cursor draws the pointer this frame: no plane, or an
    /// image larger than the plane buffers. A switch between plane and software
    /// repaints both scanout buffers whole: the sprite is baked into them.
    pub(super) fn cursor_in_software(&mut self, state: &mut crate::state::State) -> bool {
        state
            .diagnostics
            .capture
            .set_cursor_plane(self.pointer.plane.is_some());

        let Some(plane) = &self.pointer.plane else {
            return true;
        };

        // On an HDR output the plane shows a sprite pre-encoded with the frame
        // transform (`CursorImages::update`). Where that cannot match (switch off, mixed
        // SDR output, ICC grid) the frame draws the pointer, in the GPU light pass
        // (`render/gpu/cursor.rs`) or, composing on the CPU, as PQ codes. This only
        // says the pointer is not on the plane; it never forces a CPU compose.
        let size = (plane.images.size().0 as i32, plane.images.size().1 as i32);
        let cursor_refused = cursor_plane_refused(state, size);
        let software = state.diagnostics.capture.software_cursor()
            || cursor_refused
            || !plane.fits(&state.pointer.cursor)
            || !ColorFacts::allowed(state);

        if software == plane.visible {
            for buffer in &mut self.buffers {
                buffer.damage.add(state.bounds());
            }
        }

        software
    }
}

fn sanitize_cursor_size(raw: Option<(u64, u64)>) -> (u32, u32) {
    raw.filter(|&(w, h)| (1..=MAX_CURSOR_SIZE).contains(&w) && (1..=MAX_CURSOR_SIZE).contains(&h))
        .map_or(LEGACY_SIZE, |(w, h)| (w as u32, h as u32))
}

fn validate_pitch(size: (u32, u32), pitch: u32) -> Result<usize> {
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

fn plane_buffer(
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

impl crate::State {
    /// A null client cursor is one transparent pixel. Its position alone
    /// does not change the output, but capture can still need that position.
    pub(super) fn cursor_motion_needs_frame(&self) -> bool {
        !self
            .pointer
            .cursor
            .source
            .as_ref()
            .is_some_and(|source| source.surface.is_none())
            || self.pointer.cursor.image().pixels.as_slice() != [0]
            || self.capture.active()
            || self.diagnostics.capture.software_cursor()
    }
}

fn cursor_plane_refused(state: &mut crate::state::State, plane_size: (i32, i32)) -> bool {
    let rect = state.kms_cursor_rect(plane_size);
    let generation = state.pointer.cursor.generation();
    state
        .direct
        .planes
        .as_mut()
        .is_some_and(|planner| planner.sync_cursor_refusal(generation, rect))
}

#[cfg(feature = "unit-tests")]
mod tests;
