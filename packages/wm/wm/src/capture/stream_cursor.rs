//! Pointer in share streams: drawn into the slot pixels (`embedded`) or sent as
//! `cursor` and `cursor_image` events (`metadata`).
//!
//! Behavior: `docs/behavior.md` `## Screen sharing`, Cursor. The pointer is placed
//! once per loop pass from the sprite `flush_capture` already computed, so pointer
//! motion adds no wakeup and no per-event allocation; an image is encoded only when
//! it changes.

use super::{
    cursor::{self, Draw, Drawn, Placed},
    damage::FrameDamage,
    stream::Placement,
    target::Target,
};

use crate::backend::sprite::{blend_pixel, blend_row};
use crate::handlers::share::protocol::{
    wm_share_session_v1::WmShareSessionV1, wm_share_v1::CursorMode,
};

use std::{
    io::{self, Write},
    os::fd::AsFd,
};

use wm_core::layout::Rect;

const BYTES_PER_PIXEL: usize = 4;

/// Pixels blended per step, so a draw allocates nothing.
const CHUNK: usize = 64;

/// Largest cursor image side `cursor_image` carries; larger images count as hidden.
const MAX_SIDE: u32 = 256;

/// What a stream shows of the pointer.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Hidden,
    Embedded,
    Metadata,
}

impl Mode {
    pub(crate) fn from_protocol(mode: CursorMode) -> Self {
        match mode {
            CursorMode::Embedded => Self::Embedded,
            CursorMode::Metadata => Self::Metadata,
            _ => Self::Hidden,
        }
    }
}

/// Last pointer state a metadata stream told the portal.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Sent {
    x: i32,
    y: i32,
    serial: u32,
}

/// Per-stream pointer state.
#[derive(Default)]
pub(crate) struct StreamCursor {
    pub(crate) mode: Mode,
    /// Embedded: what the newest frame wants drawn, slot pixels.
    wanted: Option<Drawn>,
    /// Metadata: last `cursor` event; `None` while hidden.
    sent: Option<Sent>,
    /// Metadata: `Cursor::generation` of the last `cursor_image`.
    image_generation: Option<u64>,
    /// Metadata: serial of the last `cursor_image`.
    image_serial: u32,
}

impl StreamCursor {
    pub(crate) fn new(mode: Mode) -> Self {
        Self {
            mode,
            ..Self::default()
        }
    }

    /// Embedded: the sprite to draw now. Returns whether the stream's wanted
    /// sprite changed (the caller marks the ring fresh).
    pub(crate) fn want(&mut self, draw: Option<&Draw>) -> bool {
        let wanted = draw.map(Draw::drawn);
        let changed = wanted != self.wanted;
        self.wanted = wanted;

        changed
    }

    /// Metadata: tell the portal the pointer, only what changed since the last report.
    ///
    /// `placed` is the sprite in slot pixels, `crop` the content rectangle the
    /// positions are relative to.
    pub(crate) fn report(
        &mut self,
        object: &WmShareSessionV1,
        placed: Option<&Placed>,
        crop: Rect,
    ) {
        let visible = placed.filter(|placed| {
            placed.image.width <= MAX_SIDE
                && placed.image.height <= MAX_SIDE
                && placed.image.width > 0
                && placed.image.height > 0
        });

        let Some(placed) = visible else {
            if self.sent.take().is_some() {
                object.cursor(0, 0, 0);
            }

            return;
        };

        if self.image_generation != Some(placed.generation) && !self.send_image(object, placed) {
            return;
        }

        let (x, y) = placed.hotspot_position();
        let state = Sent {
            x: x - crop.x,
            y: y - crop.y,
            serial: self.image_serial,
        };

        if self.sent != Some(state) {
            self.sent = Some(state);
            object.cursor(state.x, state.y, state.serial);
        }
    }

    /// Send the sprite as a sealed memfd; false when it could not be made.
    fn send_image(&mut self, object: &WmShareSessionV1, placed: &Placed) -> bool {
        let image = &placed.image;
        let bytes = cursor::sprite_bytes(image);

        let Ok(file) = write_memfd(&bytes) else {
            return false;
        };

        self.image_serial = self.image_serial.wrapping_add(1).max(1);
        self.image_generation = Some(placed.generation);
        object.cursor_image(
            file.as_fd(),
            image.width,
            image.height,
            image.hotspot.0 as i32,
            image.hotspot.1 as i32,
            self.image_serial,
        );

        true
    }
}

fn write_memfd(bytes: &[u8]) -> io::Result<std::fs::File> {
    let mut file = stilra_sys::memory::anonymous_file()?;
    file.write_all(bytes)?;
    stilra_sys::memory::seal(&file)?;

    Ok(file)
}

/// The pointer image placed in slot pixels. `pointer` is the sprite on the output;
/// the hotspot must be over the source area, else the stream shows no pointer.
pub(crate) fn in_slot(placement: Placement, pointer: &Placed, mode: Mode) -> Option<Placed> {
    let source = placement.source;
    let content = placement.content;
    let (hotspot_x, hotspot_y) = pointer.hotspot_position();

    let inside = (source.x..source.x + source.w).contains(&hotspot_x)
        && (source.y..source.y + source.h).contains(&hotspot_y);

    if !inside {
        return None;
    }

    let x = content.x + scaled(hotspot_x - source.x, content.w, source.w);
    let y = content.y + scaled(hotspot_y - source.y, content.h, source.h);
    let image = pointer.image.clone();

    let sprite = if mode == Mode::Embedded {
        Rect::new(
            x - scaled(image.hotspot.0 as i32, content.w, source.w),
            y - scaled(image.hotspot.1 as i32, content.h, source.h),
            scaled(image.width as i32, content.w, source.w).max(1),
            scaled(image.height as i32, content.h, source.h).max(1),
        )
    } else {
        Rect::new(
            x - image.hotspot.0 as i32,
            y - image.hotspot.1 as i32,
            image.width as i32,
            image.height as i32,
        )
    };

    Some(Placed {
        image,
        generation: pointer.generation,
        sprite,
    })
}

fn scaled(offset: i32, to: i32, from: i32) -> i32 {
    (i64::from(offset) * i64::from(to) / i64::from(from.max(1))) as i32
}

/// The part of a placed sprite inside the content area, if any.
pub(crate) fn clipped(placed: Option<Placed>, content: Rect) -> Option<Draw> {
    let placed = placed?;
    let clipped = placed.sprite.clip(content);

    (!clipped.is_empty()).then_some(Draw { placed, clipped })
}

/// Blend the sprite over the slot pixels inside `draw.clipped`, unless the write
/// left them untouched (then the slot still shows the sprite from its last draw).
///
/// `cursor::track` puts the whole clipped rectangle into the damage whenever the
/// sprite changed or composed damage touched it, so the pixels below are clean.
pub(crate) fn draw_in_slot(target: &Target, damage: &FrameDamage, draw: &Draw) -> io::Result<()> {
    let clipped = draw.clipped;

    if damage
        .rects()
        .iter()
        .all(|rect| rect.clip(clipped).is_empty())
    {
        return Ok(());
    }

    let image = &draw.placed.image;
    let sprite = draw.placed.sprite;
    let native = sprite.w == image.width as i32 && sprite.h == image.height as i32;

    for y in clipped.y..clipped.y + clipped.h {
        let row = (y - sprite.y) as usize;
        let mut x = clipped.x;

        while x < clipped.x + clipped.w {
            let count = ((clipped.x + clipped.w - x) as usize).min(CHUNK);
            let mut bytes = [0u8; CHUNK * BYTES_PER_PIXEL];
            let mut pixels = [0u32; CHUNK];
            let span = &mut bytes[..count * BYTES_PER_PIXEL];

            target.read_span(x, y, span)?;

            for (pixel, chunk) in pixels.iter_mut().zip(span.as_chunks::<4>().0) {
                *pixel = u32::from_le_bytes(*chunk);
            }

            let pixels = &mut pixels[..count];

            if native {
                blend_row(image, row, (x - sprite.x) as usize, pixels);
            } else {
                let source_row = scaled(row as i32, image.height as i32, sprite.h) as usize;
                let start = source_row * image.width as usize;

                for (offset, pixel) in pixels.iter_mut().enumerate() {
                    let column = x - sprite.x + offset as i32;
                    let source = scaled(column, image.width as i32, sprite.w) as usize;
                    blend_pixel(pixel, image.pixels[start + source]);
                }
            }

            for (chunk, pixel) in span.as_chunks_mut::<4>().0.iter_mut().zip(pixels) {
                *chunk = pixel.to_le_bytes();
            }

            target.write_span(x, y, span)?;
            x += count as i32;
        }
    }

    Ok(())
}
