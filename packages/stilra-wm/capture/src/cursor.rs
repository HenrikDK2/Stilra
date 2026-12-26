//! The pointer as capture buffers show it: where its image sits, the damage it adds
//! and the copies that blend it over the captured pixels.

use crate::{copy::Source, damage::FrameDamage, target::Target};
use std::{io, sync::Arc};
use wm_core_api::{
    layout::Rect,
    sprite::{Image, SPAN_PIXELS, blend_le_span, blend_row},
};

const BYTES_PER_PIXEL: usize = 4;

/// What a buffer shows of the pointer: a rectangle and the image version.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Drawn {
    pub rect: Rect,
    pub generation: u64,
}

/// The pointer image placed on a source.
#[derive(Clone)]
pub struct Placed {
    pub image: Arc<Image>,
    /// Version of `image`: another number is another image.
    pub generation: u64,
    /// Where the image sits in source pixels, unclipped: pointer minus hotspot.
    pub sprite: Rect,
}

impl Placed {
    /// The hotspot (pointer) position in source pixels.
    #[inline]
    pub fn hotspot_position(&self) -> (i32, i32) {
        (
            self.sprite.x + self.image.hotspot.0 as i32,
            self.sprite.y + self.image.hotspot.1 as i32,
        )
    }

    /// What a presented frame shows of the pointer, unclipped.
    #[inline]
    pub fn drawn(&self) -> Drawn {
        Drawn {
            rect: self.sprite,
            generation: self.generation,
        }
    }

    /// Whether the hotspot is inside `bounds`.
    #[inline]
    pub fn within(&self, bounds: Rect) -> bool {
        let (x, y) = self.hotspot_position();

        (bounds.x..bounds.x + bounds.w).contains(&x) && (bounds.y..bounds.y + bounds.h).contains(&y)
    }

    /// The image relative to the origin of `bounds`; `None` unless the hotspot is inside.
    pub fn local_to(&self, bounds: Rect) -> Option<Self> {
        if !self.within(bounds) {
            return None;
        }

        let mut placed = self.clone();
        placed.sprite.x -= bounds.x;
        placed.sprite.y -= bounds.y;

        Some(placed)
    }
}

/// A sprite draw decided on the main thread.
#[derive(Clone)]
pub struct Draw {
    pub placed: Placed,
    /// The part of the sprite the buffer shows.
    pub clipped: Rect,
}

impl Draw {
    /// What the buffer holds once the draw landed.
    #[inline]
    pub fn drawn(&self) -> Drawn {
        Drawn {
            rect: self.clipped,
            generation: self.placed.generation,
        }
    }
}

/// The cursor image as ARGB8888 bytes: the source of a cursor session's frames.
pub fn sprite_bytes(image: &Image) -> Vec<u8> {
    image
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_le_bytes())
        .collect()
}

/// Add the cursor's share of a buffer's damage.
///
/// `drawn` is what the buffer last received, `wanted` what it gets now. A move
/// or a new image damages old and new rectangles, so the copy restores the pixels
/// under the old sprite from the composed frame. Composed damage touching the
/// sprite re-copies its whole rectangle, so the sprite is drawn over clean pixels.
pub fn track(damage: &mut FrameDamage, drawn: Option<Drawn>, wanted: Option<Drawn>) {
    if drawn != wanted {
        damage.add(drawn.map(|d| d.rect).unwrap_or_default());
        damage.add(wanted.map(|d| d.rect).unwrap_or_default());
        return;
    }

    let Some(wanted) = wanted else {
        return;
    };

    let touched = damage
        .rects()
        .iter()
        .any(|rect| !rect.clip(wanted.rect).is_empty());

    if touched {
        damage.add(wanted.rect);
    }
}

/// Blend the image over the source pixels inside `draw.clipped` and write the
/// result. The target already holds the clean source pixels there; the source
/// supplies what the translucent parts cover.
pub fn draw(source: &Source<'_>, target: &Target, draw: &Draw) -> io::Result<()> {
    let image = &draw.placed.image;
    let sprite = draw.placed.sprite;
    let clipped = draw.clipped;

    for y in clipped.y..clipped.y + clipped.h {
        let row = (y - sprite.y) as usize;
        let mut x = clipped.x;

        while x < clipped.x + clipped.w {
            let count = ((clipped.x + clipped.w - x) as usize).min(SPAN_PIXELS);
            let mut bytes = [0u8; SPAN_PIXELS * BYTES_PER_PIXEL];
            let span = &mut bytes[..count * BYTES_PER_PIXEL];
            let start = y as usize * source.stride + x as usize * BYTES_PER_PIXEL;
            let under = &source.frame[start..start + span.len()];

            blend_le_span(span, Some(under), |pixels| {
                blend_row(image, row, (x - sprite.x) as usize, pixels);
            });

            target.write_span(x, y, span)?;
            x += count as i32;
        }
    }

    Ok(())
}

/// Where the sprite was at the last flush, and when it got there.
#[derive(Default)]
pub struct Pointer {
    drawn: Option<Drawn>,
    /// CLOCK_MONOTONIC time of the flush that first saw the sprite at `drawn`.
    moved_ns: u64,
}

impl Pointer {
    /// Record the sprite; returns when it got there, for presentation times.
    pub fn update(&mut self, placed: Option<&Placed>) -> u64 {
        let drawn = placed.map(Placed::drawn);

        if drawn != self.drawn {
            self.drawn = drawn;
            self.moved_ns = stilra_sys::time::monotonic_ns();
        }

        self.moved_ns
    }
}
