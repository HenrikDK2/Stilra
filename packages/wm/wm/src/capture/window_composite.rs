//! Off-screen composite of a captured toplevel's tree into its staging image.
//!
//! Reads each surface's own pixels or the client buffer it scans out directly.
//! Covered and hidden windows composite like visible ones.

use super::tree::Member;
use crate::{render::direct::DirectPresent, state::Surface};
use wm_core::layout::Rect;

const BYTES_PER_PIXEL: usize = 4;

/// Shown where no tree surface covers the window (BGRX, opaque black).
const EMPTY: [u8; 4] = [0, 0, 0, 255];

/// The staging image a window composite writes into.
pub(super) struct Canvas<'a> {
    pub(super) pixels: &'a mut [u8],
    pub(super) width: i32,
}

/// Repaint every rectangle of `damage` from the tree surfaces in `members`, bottom first.
pub(super) fn composite(
    canvas: &mut Canvas<'_>,
    damage: &[Rect],
    surfaces: &[Surface],
    members: &[Member],
) {
    for rect in damage {
        fill(canvas, *rect);

        for member in members {
            let area = rect.clip(member.image);
            let surface = &surfaces[member.index];

            if area.w <= 0 || area.h <= 0 {
                continue;
            }

            paint(canvas, area, surface, member.image);
        }
    }
}

fn fill(canvas: &mut Canvas<'_>, rect: Rect) {
    for y in rect.y..rect.y + rect.h {
        let row = canvas_row(canvas, rect, y);
        row.as_chunks_mut::<BYTES_PER_PIXEL>().0.fill(EMPTY);
    }
}

/// Composite `area` (window coordinates) of `surface`, whose image lies at `image`.
fn paint(canvas: &mut Canvas<'_>, area: Rect, surface: &Surface, image: Rect) {
    if let Some(color) = surface.solid_pixel {
        for y in area.y..area.y + area.h {
            blend_color(canvas_row(canvas, area, y).as_chunks_mut::<4>().0, color);
        }

        return;
    }

    let image_width = surface.image_w as usize;
    let column = (area.x - image.x) as usize * BYTES_PER_PIXEL;
    let width = area.w as usize * BYTES_PER_PIXEL;

    // Direct scanout keeps the client buffer instead of copying it into `pixels`.
    // GPU leases have no CPU view; captures force composition before they are read.
    if let Some(source) = surface.held.as_ref().and_then(DirectPresent::source) {
        let first = (area.y - image.y) as usize;
        let stride = canvas.width as usize * BYTES_PER_PIXEL;
        let start = (area.y as usize * canvas.width as usize + area.x as usize) * BYTES_PER_PIXEL;

        // A truncated client pool leaves the area black rather than faulting wm.
        let _ = source.copy_rows(
            (column / BYTES_PER_PIXEL, first),
            &mut canvas.pixels[start..],
            stride,
            width,
            area.h as usize,
        );
        return;
    }

    let pixels = surface.physical_pixels();

    if pixels.len() < image_width * surface.image_h as usize * BYTES_PER_PIXEL {
        return;
    }

    for y in area.y..area.y + area.h {
        let line = (y - image.y) as usize;
        let start = line * image_width * BYTES_PER_PIXEL + column;
        let source = &pixels[start..start + width];
        let row = canvas_row(canvas, area, y);

        if !surface.alpha {
            row.copy_from_slice(source);
            continue;
        }

        let target = row.as_chunks_mut::<BYTES_PER_PIXEL>().0;

        // Uniform rows are stored as one color; their `pixels` row may be stale.
        match surface.solid_rows.get(line).copied().flatten() {
            Some(color) => blend_color(target, color),
            None => stilra_sys_pixels::blend::blend_argb(
                target,
                source.as_chunks::<BYTES_PER_PIXEL>().0,
                None,
            ),
        }
    }
}

/// Premultiplied `color` over every pixel of `row`.
fn blend_color(row: &mut [[u8; 4]], color: [u8; 4]) {
    if color[3] == u8::MAX {
        row.fill(color);
        return;
    }

    let remaining = u16::from(u8::MAX - color[3]);

    for pixel in row {
        for channel in 0..3 {
            let under = u16::from(pixel[channel]) * remaining / u16::from(u8::MAX);
            pixel[channel] = color[channel].saturating_add(under as u8);
        }
    }
}

/// Bytes of canvas row `y` under `rect`'s columns.
fn canvas_row<'a>(canvas: &'a mut Canvas<'_>, rect: Rect, y: i32) -> &'a mut [u8] {
    let start = (y as usize * canvas.width as usize + rect.x as usize) * BYTES_PER_PIXEL;
    let end = start + rect.w as usize * BYTES_PER_PIXEL;

    &mut canvas.pixels[start..end]
}

/// Where a window frame's pixels are read from.
pub(in crate::capture) enum Image {
    /// The toplevel's own pixels: one opaque surface, all of it in `Surface.pixels`.
    Pixels,
    /// The composited staging image.
    Staging,
}

/// Pick a single-copy source for a one-surface window, else the staging composite.
pub(super) fn single_image(toplevel: &Surface, members: usize) -> Image {
    let bytes = toplevel.image_w as usize * toplevel.image_h as usize * BYTES_PER_PIXEL;

    if members != 1 || toplevel.alpha || toplevel.held.is_some() {
        return Image::Staging;
    }

    if toplevel.physical_pixels().len() < bytes {
        return Image::Staging;
    }

    Image::Pixels
}

impl Image {
    pub(in crate::capture) fn pixels<'a>(
        &self,
        root: &'a Surface,
        staging: &'a crate::state::PixelStorage,
    ) -> (&'a crate::state::PixelStorage, usize, usize) {
        let stride = root.image_w as usize * BYTES_PER_PIXEL;

        match *self {
            Self::Pixels => (root.physical_pixels(), 0, stride),
            Self::Staging => (staging, 0, stride),
        }
    }
}
