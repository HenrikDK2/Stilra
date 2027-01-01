//! Off-screen composite of a captured toplevel's tree into its staging image.
//!
//! Reads each surface's own pixels or the client buffer it scans out directly.
//! Covered and hidden windows composite like visible ones.

use crate::tree::Member;
use wm_commit_model::direct::DirectPresent;
use wm_commit_model::direct::Pixel;
use wm_core_api::layout::Rect;
use wm_core_api::pixels::PixelStorage;
use wm_ops_base::pixels::PhysicalPixels as _;
use wm_state::Surface;

const BYTES_PER_PIXEL: usize = 4;

/// Shown where no tree surface covers the window (BGRX, opaque black).
const EMPTY: [u8; 4] = [0, 0, 0, 255];

/// The staging image a window composite writes into.
pub struct Canvas<'a> {
    pub pixels: &'a mut [u8],
    pub width: i32,
}

/// Repaint every rectangle of `damage` from the tree surfaces in `members`, bottom first.
pub fn composite(
    canvas: &mut Canvas<'_>,
    damage: &[Rect],
    surfaces: &[Surface],
    members: &[Member],
) {
    for rect in damage {
        // A bottom surface that covers the rectangle replaces it in one pass.
        let covering = members.first().is_some_and(|bottom| {
            rect.clip(bottom.image) == *rect && readable(&surfaces[bottom.index])
        });

        if !covering {
            fill(canvas, *rect);
        }

        for (index, member) in members.iter().enumerate() {
            let area = rect.clip(member.image);
            let surface = &surfaces[member.index];

            if area.w <= 0 || area.h <= 0 {
                continue;
            }

            let over = if covering && index == 0 {
                Over::Empty
            } else {
                Over::Canvas
            };
            paint(canvas, area, surface, member.image, over);
        }
    }
}

/// What a surface is blended over.
#[derive(Clone, Copy)]
pub enum Over {
    /// [`EMPTY`], whatever the canvas holds.
    Empty,
    Canvas,
}

/// Whether `surface` surely provides every pixel of its image. A client buffer may be
/// truncated and then leaves the rest of its area as it was.
fn readable(surface: &Surface) -> bool {
    let bytes = surface.image.w as usize * surface.image.h as usize * BYTES_PER_PIXEL;
    let client_buffer = surface.held.as_ref().and_then(DirectPresent::source);

    surface.image.solid_pixel.is_some()
        || client_buffer.is_none() && surface.physical_pixels().len() >= bytes
}

pub fn fill(canvas: &mut Canvas<'_>, rect: Rect) {
    for y in rect.y..rect.y + rect.h {
        let row = canvas_row(canvas, rect, y);
        row.as_chunks_mut::<BYTES_PER_PIXEL>().0.fill(EMPTY);
    }
}

/// Composite `area` (window coordinates) of `surface`, whose image lies at `image`.
pub fn paint(canvas: &mut Canvas<'_>, area: Rect, surface: &Surface, image: Rect, over: Over) {
    if let Some(color) = surface.image.solid_pixel {
        for y in area.y..area.y + area.h {
            blend_color(
                canvas_row(canvas, area, y).as_chunks_mut::<4>().0,
                color,
                over,
            );
        }

        return;
    }

    let image_width = surface.image.w as usize;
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
            Pixel {
                x: column / BYTES_PER_PIXEL,
                y: first,
            },
            &mut canvas.pixels[start..],
            stride,
            width,
            area.h as usize,
        );
        return;
    }

    let pixels = surface.physical_pixels();

    if pixels.len() < image_width * surface.image.h as usize * BYTES_PER_PIXEL {
        return;
    }

    for y in area.y..area.y + area.h {
        let line = (y - image.y) as usize;
        let start = line * image_width * BYTES_PER_PIXEL + column;
        let source = &pixels[start..start + width];
        let row = canvas_row(canvas, area, y);

        if !surface.image.alpha {
            row.copy_from_slice(source);
            continue;
        }

        let target = row.as_chunks_mut::<BYTES_PER_PIXEL>().0;

        let source = source.as_chunks::<BYTES_PER_PIXEL>().0;

        // Uniform rows are stored as one color; their `pixels` row may be stale.
        match (surface.image.solid_rows.get(line).copied().flatten(), over) {
            (Some(color), _) => blend_color(target, color, over),
            (None, Over::Empty) => {
                for (target, &source) in target.iter_mut().zip(source) {
                    *target = over_empty(source);
                }
            }
            (None, Over::Canvas) => stilra_sys_pixels::blend::blend_argb(target, source, None),
        }
    }
}

/// A premultiplied `color` over [`EMPTY`]: nothing of the black shows, only its alpha.
fn over_empty(color: [u8; 4]) -> [u8; 4] {
    let [blue, green, red, _] = color;
    [blue, green, red, EMPTY[3]]
}

/// Premultiplied `color` over every pixel of `row`.
fn blend_color(row: &mut [[u8; 4]], color: [u8; 4], over: Over) {
    if color[3] == u8::MAX || matches!(over, Over::Empty) {
        row.fill(over_empty(color));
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
pub enum Image {
    /// The toplevel's own pixels: one opaque surface, all of it in `Surface.pixels`.
    Pixels,
    /// The composited staging image.
    Staging,
}

/// Pick a single-copy source for a one-surface window, else the staging composite.
pub fn single_image(toplevel: &Surface, members: usize) -> Image {
    let bytes = toplevel.image.w as usize * toplevel.image.h as usize * BYTES_PER_PIXEL;

    if members != 1 || toplevel.image.alpha || toplevel.held.is_some() {
        return Image::Staging;
    }

    if toplevel.physical_pixels().len() < bytes {
        return Image::Staging;
    }

    Image::Pixels
}

/// Where a composited image's bytes live.
pub struct ImagePixels<'a> {
    pub pixels: &'a PixelStorage,
    pub offset: usize,
    pub stride: usize,
}

impl Image {
    pub fn pixels<'a>(&self, root: &'a Surface, staging: &'a PixelStorage) -> ImagePixels<'a> {
        let stride = root.image.w as usize * BYTES_PER_PIXEL;

        let pixels = match *self {
            Self::Pixels => root.physical_pixels(),
            Self::Staging => staging,
        };

        ImagePixels {
            pixels,
            offset: 0,
            stride,
        }
    }
}
