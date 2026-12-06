//! Solid fills and border rectangles for the software frame.
use wm_core::layout::Rect;

/// Border strips of `tile`, `width` pixels wide; corners overlap.
pub(crate) fn edges(tile: Rect, width: i32) -> [Rect; 4] {
    [
        Rect::new(tile.x, tile.y, tile.w, width),
        Rect::new(tile.x, tile.y + tile.h - width, tile.w, width),
        Rect::new(tile.x, tile.y, width, tile.h),
        Rect::new(tile.x + tile.w - width, tile.y, width, tile.h),
    ]
}

pub(super) fn fill(frame: &mut [u8], stride: usize, r: Rect, color: [u8; 4]) {
    if r.w == 0 || r.h == 0 {
        return;
    }

    let start = (r.y as usize * stride + r.x as usize) * 4;
    let width = r.w as usize;
    let height = r.h as usize;
    let pixels = frame[start..].as_chunks_mut::<4>().0;
    let block = [color; 16];
    let fill_span = |span: &mut [[u8; 4]]| {
        let (blocks, tail) = span.as_chunks_mut::<16>();
        blocks.fill(block);
        tail.fill(color);
    };

    if width == stride {
        fill_span(&mut pixels[..width * height]);
    } else {
        for row in pixels.chunks_mut(stride).take(height) {
            fill_span(&mut row[..width]);
        }
    }
}

impl crate::state::State {
    pub(crate) fn desktop_pixel(&self) -> [u8; 4] {
        let [blue, green, red, _] = self
            .theme
            .desktop_background
            .premultiplied_argb()
            .to_le_bytes();
        [blue, green, red, 255]
    }
}

/// Straight RGBA config color as a premultiplied frame pixel (BGRA bytes).
pub(crate) fn premultiplied(rgba: [u8; 4]) -> [u8; 4] {
    let [r, g, b, a] = rgba.map(u16::from);
    let scale = |c: u16| (c * a / 255) as u8;

    [scale(b), scale(g), scale(r), a as u8]
}

/// Border strips of `tile` that do not overlap, so blending touches each pixel once.
pub(crate) fn strips(tile: Rect, width: i32) -> [Rect; 4] {
    [
        Rect::new(tile.x, tile.y, tile.w, width),
        Rect::new(tile.x, tile.y + tile.h - width, tile.w, width),
        Rect::new(tile.x, tile.y + width, width, tile.h - 2 * width),
        Rect::new(
            tile.x + tile.w - width,
            tile.y + width,
            width,
            tile.h - 2 * width,
        ),
    ]
}

/// Draws a straight RGBA border color over the frame inside `damage`,
/// blending when it is translucent.
pub(crate) fn blend_strips(
    frame: &mut [u8],
    stride: usize,
    tile: Rect,
    damage: Rect,
    rgba: [u8; 4],
    border_width: i32,
) {
    for strip in strips(tile, border_width) {
        blend_rect(frame, stride, strip.clip(damage), rgba);
    }
}

pub(super) fn blend_rect(frame: &mut [u8], stride: usize, rect: Rect, rgba: [u8; 4]) {
    if rect.w <= 0 || rect.h <= 0 {
        return;
    }

    let color = premultiplied(rgba);
    let keep = 255 - u16::from(color[3]);

    if keep == 0 {
        fill(frame, stride, rect, color);
        return;
    }

    for y in rect.y..rect.y + rect.h {
        let start = (y as usize * stride + rect.x as usize) * 4;

        for p in frame[start..start + rect.w as usize * 4]
            .as_chunks_mut::<4>()
            .0
        {
            for i in 0..4 {
                p[i] = color[i].saturating_add((u16::from(p[i]) * keep / 255) as u8);
            }
        }
    }
}

pub(super) fn clear_around(frame: &mut [u8], stride: usize, r: Rect, cover: Rect, color: [u8; 4]) {
    if cover.w == 0 || cover.h == 0 {
        fill(frame, stride, r, color);
        return;
    }

    let right = cover.x + cover.w;
    let bottom = cover.y + cover.h;

    for gap in [
        Rect::new(r.x, r.y, r.w, cover.y - r.y),
        Rect::new(r.x, bottom, r.w, r.y + r.h - bottom),
        Rect::new(r.x, cover.y, cover.x - r.x, cover.h),
        Rect::new(right, cover.y, r.x + r.w - right, cover.h),
    ] {
        if gap.w > 0 && gap.h > 0 {
            fill(frame, stride, gap, color);
        }
    }
}
