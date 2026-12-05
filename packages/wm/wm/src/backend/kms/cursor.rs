//! Cursor images for the KMS cursor plane and the software cursor.
//!
//! The plane alternates between two 64x64 buffers: a shape change writes the
//! hidden one and the next flip shows it. Pointer motion only moves the plane.

use super::{CursorPlane, Plan, Session, plan::Result};
use crate::cursor_theme::Image;
use crate::handlers::cursor_shape::Cursor;
use stilra_sys::drm;
use wm_core::layout::Rect;

/// Cursor plane buffer side in pixels.
const SIDE: u32 = 64;

pub(super) struct CursorImages {
    fbs: [u32; 2],
    maps: [drm::DumbMapping<'static>; 2],
    pitch: usize,
    shown: usize,
    generation: u64,
}

impl CursorImages {
    /// Both plane buffers, the first showing `image`.
    pub(super) fn new(card: &drm::Card, image: &Image) -> Result<Self> {
        let (first, pitch) = plane_buffer(card)?;
        let (second, _) = plane_buffer(card)?;

        let mut images = Self {
            fbs: [first.0, second.0],
            maps: [first.1, second.1],
            pitch,
            shown: 0,
            generation: 0,
        };

        images.write(0, image)?;

        Ok(images)
    }

    /// Framebuffer the plane shows.
    pub(super) fn fb(&self) -> u32 {
        self.fbs[self.shown]
    }

    /// Write `image` to the hidden buffer when `generation` is new; returns the
    /// framebuffer to show then.
    pub(super) fn update(&mut self, image: &Image, generation: u64) -> Result<Option<u32>> {
        if generation == self.generation {
            return Ok(None);
        }

        let hidden = self.shown ^ 1;
        self.write(hidden, image)?;
        self.shown = hidden;
        self.generation = generation;

        Ok(Some(self.fb()))
    }

    fn write(&mut self, index: usize, image: &Image) -> Result<()> {
        let map = &mut self.maps[index];
        let width = image.width.min(SIDE) as usize;
        let mut row = [0; SIDE as usize * 4];

        for y in 0..SIDE as usize {
            row.fill(0);

            if y < image.height as usize {
                let start = y * image.width as usize;

                for (bytes, pixel) in row
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(&image.pixels[start..start + width])
                {
                    *bytes = pixel.to_le_bytes();
                }
            }

            map.write(y * self.pitch, &row)?;
        }

        Ok(())
    }
}

/// The cursor plane with its properties and images; `None` without a plane or
/// when its buffers cannot be made (software cursor).
pub(super) fn plane(plan: &Plan) -> Result<Option<CursorPlane<'_>>> {
    let card = &plan.card;

    let Some(id) = plan.cursor else {
        return Ok(None);
    };

    let Ok(images) = CursorImages::new(card, &Image::arrow()) else {
        return Ok(None);
    };

    let prop = |key: &str| -> Result<_> {
        let p = plan
            .props
            .iter()
            .find(|p| p.0 == id && p.1 == key)
            .ok_or("missing cursor property")?;

        Ok(card.scalar_property(p.2)?)
    };

    Ok(Some(CursorPlane {
        id,
        fb: prop("FB_ID")?,
        crtc: prop("CRTC_ID")?,
        x: prop("CRTC_X")?,
        y: prop("CRTC_Y")?,
        images,
    }))
}

impl CursorPlane<'_> {
    /// Move the plane to the sprite for a pointer at `pointer`, switching to a
    /// new image first when the cursor changed.
    pub(super) fn place(
        &mut self,
        req: &mut drm::AtomicRequest,
        pointer: Rect,
        cursor: &Cursor,
    ) -> Result<()> {
        let image = cursor.image();
        let sprite = sprite_rect(pointer, image);

        if let Some(fb) = self.images.update(image, cursor.generation())? {
            req.set(self.id, &self.fb, fb.into())?;
        }

        req.set(self.id, &self.x, sprite.x as u64)?;
        req.set(self.id, &self.y, sprite.y as u64)?;

        Ok(())
    }
}

impl Session<'_> {
    /// A new cursor image redraws like a pointer move.
    pub(super) fn note_cursor_image(&mut self, cursor: &Cursor) {
        if cursor.generation() != self.cursor_generation {
            self.cursor_generation = cursor.generation();
            self.cursor_moved = true;
        }
    }
}

fn plane_buffer(card: &drm::Card) -> Result<((u32, drm::DumbMapping<'static>), usize)> {
    let dumb = card.create_dumb(SIDE, SIDE, 32)?;
    let pitch = dumb.pitch();

    let fb = card.add_fb2(drm::Framebuffer {
        width: SIDE,
        height: SIDE,
        pixel_format: u32::from_le_bytes(*b"AR24"),
        handles: [dumb.handle(), 0, 0, 0],
        pitches: [pitch, 0, 0, 0],
        ..Default::default()
    })?;

    Ok(((fb, dumb.into_mapping()?), pitch as usize))
}

/// Where `image` sits for a pointer at `pointer` (the rectangle's origin).
pub(super) fn sprite_rect(pointer: Rect, image: &Image) -> Rect {
    Rect::new(
        pointer.x - image.hotspot.0 as i32,
        pointer.y - image.hotspot.1 as i32,
        image.width as i32,
        image.height as i32,
    )
}

/// Blend sprite row `row` (premultiplied ARGB) over `pixels` (XRGB8888), which
/// start at sprite column `column`.
pub(super) fn blend_row(image: &Image, row: usize, column: usize, pixels: &mut [u32]) {
    let start = row * image.width as usize + column;
    let sprite = &image.pixels[start..start + pixels.len()];

    for (pixel, &over) in pixels.iter_mut().zip(sprite) {
        let alpha = over >> 24;

        if alpha == 0xff {
            *pixel = over;
            continue;
        }

        if alpha == 0 {
            continue;
        }

        let keep = 255 - alpha;
        let mut out = 0;

        for shift in [0, 8, 16] {
            let under = (*pixel >> shift) & 0xff;
            let top = (over >> shift) & 0xff;
            let value = (top + (under * keep + 127) / 255).min(255);
            out |= value << shift;
        }

        *pixel = out;
    }
}
