//! A window waiting for its client to answer a resize shows its last buffer at
//! the old size. Where that buffer does not reach the new tile, its edge pixels
//! repeat outward, so a retiled window never shows a blank area. Terminals and
//! most apps have a uniform edge, so the padding reads as the window itself.
use super::{Rect, Surface};
use crate::state::State;

/// Whether `surface` pads its buffer inside its content area right now.
pub(super) fn active(surface: &Surface) -> bool {
    surface.size.waiting()
        && surface.image_w > 0
        && surface.image_h > 0
        && !surface.ten_bit
        && surface.hdr.is_none()
        && surface.buffer_rect().clip(surface.content()) != surface.content()
}

/// Paint the padded part of `area` (inside the content area, outside `buffer`).
pub(super) fn paint(frame: &mut [u8], stride: usize, surface: &Surface, area: Rect, buffer: Rect) {
    let source_stride = surface.image_w as usize * 4;
    let buffer_right = buffer.x + buffer.w;
    let area_right = area.x + area.w;

    // Columns left of, across and right of the buffer, clipped to the area.
    let left = (area.x, area_right.min(buffer.x));
    let middle = (area.x.max(buffer.x), area_right.min(buffer_right));
    let right = (area.x.max(buffer_right), area_right);

    for y in area.y..area.y + area.h {
        let row = &mut frame[y as usize * stride * 4..(y as usize + 1) * stride * 4];
        let inside_rows = y >= buffer.y && y < buffer.y + buffer.h;

        if let Some(color) = surface.solid_pixel {
            if inside_rows {
                fill(surface, span(row, left), color);
                fill(surface, span(row, right), color);
            } else {
                fill(surface, span(row, (area.x, area_right)), color);
            }

            continue;
        }

        let source_y = (y - buffer.y).clamp(0, buffer.h - 1) as usize;
        let source = &surface.pixels[source_y * source_stride..(source_y + 1) * source_stride];
        let first = source.first_chunk::<4>().copied().unwrap_or_default();
        let last = source.last_chunk::<4>().copied().unwrap_or_default();
        fill(surface, span(row, left), first);
        fill(surface, span(row, right), last);

        // Rows above or below the buffer repeat its nearest row.
        if !inside_rows && middle.0 < middle.1 {
            let start = (middle.0 - buffer.x) as usize * 4;
            let end = (middle.1 - buffer.x) as usize * 4;
            copy(surface, span(row, middle), &source[start..end]);
        }
    }
}

/// The frame pixels of columns `from..to` in `row`; empty when `to <= from`.
fn span(row: &mut [u8], (from, to): (i32, i32)) -> &mut [u8] {
    if to <= from {
        return &mut [];
    }

    &mut row[from as usize * 4..to as usize * 4]
}

fn fill(surface: &Surface, dest: &mut [u8], color: [u8; 4]) {
    let pixels = dest.as_chunks_mut::<4>().0;

    if !surface.alpha || color[3] == 255 {
        pixels.fill(color);
        return;
    }

    // Premultiplied source over the frame.
    let transparency = 255 - u16::from(color[3]);

    for pixel in pixels {
        for channel in 0..3 {
            let below = u16::from(pixel[channel]) * transparency / 255;
            pixel[channel] = color[channel].saturating_add(below as u8);
        }
    }
}

fn copy(surface: &Surface, dest: &mut [u8], source: &[u8]) {
    if surface.alpha {
        stilra_sys::memory::blend_argb(
            dest.as_chunks_mut::<4>().0,
            source.as_chunks::<4>().0,
            None,
        );
    } else {
        dest.copy_from_slice(source);
    }
}

impl State {
    /// While a window pads its buffer, any commit may change the repeated edge
    /// pixels, and the commit that answers its size removes the padding.
    pub(crate) fn damage_padding(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        let padded = active(surface);
        let answered = surface.size.committed();

        if surface.rect.is_none() || !(padded || answered) {
            return;
        }

        let content = surface.content();
        self.dirty.add(content);

        if self.effects_enabled {
            self.backdrop.damage(surface.id, content, &mut self.dirty);
        }
    }
}
