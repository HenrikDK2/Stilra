//! Off-screen composite of a captured toplevel's tree into its staging image.
//!
//! Reads each surface's own pixels, the client buffer it scans out directly, or,
//! for the frame-image surface, the output frame span its import wrote. Covered
//! and hidden windows composite like visible ones.

use super::tree::Member;
use crate::{render::direct::DirectPresent, state::Surface};
use wm_core::layout::Rect;

const BYTES_PER_PIXEL: usize = 4;

/// Shown where no tree surface covers the window (BGRX, opaque black).
const EMPTY: [u8; 4] = [0, 0, 0, 255];

/// The output frame span holding a surface's pixels instead of `Surface.pixels`.
///
/// Frame-image import writes the top opaque surface's visible part straight into
/// the output frame, so the display path needs no extra copy for capture.
#[derive(Clone, Copy)]
pub(in crate::capture) struct FrameSpan<'a> {
    pub(super) id: u32,
    pub(super) frame: &'a [u8],
    /// Output frame width in pixels.
    pub(super) width: usize,
    /// The surface's buffer on the output.
    pub(super) buffer: Rect,
    /// Part of `buffer` held only in `frame`, in output coordinates.
    pub(super) visible: Rect,
}

pub(in crate::capture) fn frame_span(
    image: crate::render::visibility::FrameImage,
    frame: &[u8],
    width: i32,
) -> FrameSpan<'_> {
    FrameSpan {
        id: image.id,
        frame,
        width: width as usize,
        buffer: image.buffer,
        visible: image.visible,
    }
}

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
    span: Option<FrameSpan<'_>>,
) {
    for rect in damage {
        fill(canvas, *rect);

        for member in members {
            let area = rect.clip(member.image);
            let surface = &surfaces[member.index];

            if area.w <= 0 || area.h <= 0 {
                continue;
            }

            match span.filter(|span| span.id == surface.id) {
                Some(span) => paint_frame_image(canvas, area, surface, member.image, span),
                None => paint(canvas, area, surface, member.image),
            }
        }
    }
}

/// Composite the frame-image surface (always opaque): visible span from the frame.
fn paint_frame_image(
    canvas: &mut Canvas<'_>,
    area: Rect,
    surface: &Surface,
    image: Rect,
    span: FrameSpan<'_>,
) {
    let shadow = Shadow::new(surface, span);

    let Some(shadow) = shadow else {
        return;
    };

    let first = (area.x - image.x) as usize;
    let end = first + area.w as usize;
    let shown_columns = shadow.local.x as usize..(shadow.local.x + shadow.local.w) as usize;
    let shown_lines = shadow.local.y..shadow.local.y + shadow.local.h;

    for y in area.y..area.y + area.h {
        let line = y - image.y;

        // Columns `start..stop` of this line live in the frame; the rest in `pixels`.
        let (start, stop) = if shown_lines.contains(&line) {
            (
                shown_columns.start.clamp(first, end),
                shown_columns.end.clamp(first, end),
            )
        } else {
            (end, end)
        };

        let frame_row =
            ((span.buffer.y + line) as usize * span.width) as isize + span.buffer.x as isize;
        let row = canvas_row(canvas, area, y);

        for (columns, from_frame) in [
            (first..start, false),
            (start..stop, true),
            (stop..end, false),
        ] {
            if columns.is_empty() {
                continue;
            }

            let target =
                (columns.start - first) * BYTES_PER_PIXEL..(columns.end - first) * BYTES_PER_PIXEL;

            let source = if from_frame {
                let offset = (frame_row + columns.start as isize) as usize * BYTES_PER_PIXEL;
                &span.frame[offset..offset + columns.len() * BYTES_PER_PIXEL]
            } else {
                let offset = shadow.offset(line, columns.start);
                &surface.pixels[offset..offset + columns.len() * BYTES_PER_PIXEL]
            };

            row[target].copy_from_slice(source);
        }
    }
}

/// Layout of a frame-image surface's `pixels`: dense rows, or only the margins
/// around the visible span packed without the omitted middle (`render/margins.rs`).
struct Shadow {
    /// Visible span in buffer coordinates.
    local: Rect,
    stride: usize,
    packed: bool,
}

impl Shadow {
    fn new(surface: &Surface, span: FrameSpan<'_>) -> Option<Self> {
        let stride = surface.image_w as usize * BYTES_PER_PIXEL;
        let local = Rect::new(
            span.visible.x - span.buffer.x,
            span.visible.y - span.buffer.y,
            span.visible.w,
            span.visible.h,
        );

        let dense = stride * surface.image_h as usize;
        let margins = dense - local.w as usize * local.h as usize * BYTES_PER_PIXEL;

        match surface.pixels.len() {
            len if len == dense => Some(Self {
                local,
                stride,
                packed: false,
            }),
            len if len == margins => Some(Self {
                local,
                stride,
                packed: true,
            }),
            _ => None,
        }
    }

    /// Byte offset of `column` in buffer row `line`, a pixel outside the visible span.
    fn offset(&self, line: i32, column: usize) -> usize {
        let column_bytes = column * BYTES_PER_PIXEL;

        if !self.packed {
            return line as usize * self.stride + column_bytes;
        }

        let omitted = self.local.w as usize * BYTES_PER_PIXEL;
        let above = line.min(self.local.y) as usize;
        let beside = (line - self.local.y).clamp(0, self.local.h) as usize;
        let below = (line - self.local.y - self.local.h).max(0) as usize;
        let row = above * self.stride + beside * (self.stride - omitted) + below * self.stride;

        // Right of the span, the packed row skips the visible bytes.
        if (self.local.y..self.local.y + self.local.h).contains(&line)
            && column >= (self.local.x + self.local.w) as usize
        {
            return row + column_bytes - omitted;
        }

        row + column_bytes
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
            None => stilra_sys::memory::blend_argb(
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
    /// The output frame from this byte offset: the unclipped frame-image surface.
    Frame(usize),
    /// The composited staging image.
    Staging,
}

/// Pick a single-copy source for a one-surface window, else the staging composite.
pub(super) fn single_image(
    toplevel: &Surface,
    members: usize,
    span: Option<FrameSpan<'_>>,
) -> Image {
    let bytes = toplevel.image_w as usize * toplevel.image_h as usize * BYTES_PER_PIXEL;

    if members != 1 || toplevel.alpha || toplevel.held.is_some() {
        return Image::Staging;
    }

    // Unclipped on the output: the frame holds every pixel at the buffer's place,
    // and `pixels` may be released entirely.
    if let Some(span) = span.filter(|span| span.id == toplevel.id) {
        if span.visible != span.buffer {
            return Image::Staging;
        }

        let offset =
            (span.buffer.y as usize * span.width + span.buffer.x as usize) * BYTES_PER_PIXEL;
        return Image::Frame(offset);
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
        output: &'a crate::state::PixelStorage,
        width: i32,
    ) -> (&'a crate::state::PixelStorage, usize, usize) {
        let stride = root.image_w as usize * BYTES_PER_PIXEL;

        match *self {
            Self::Pixels => (root.physical_pixels(), 0, stride),
            Self::Frame(offset) => (output, offset, width as usize * BYTES_PER_PIXEL),
            Self::Staging => (staging, 0, stride),
        }
    }
}
