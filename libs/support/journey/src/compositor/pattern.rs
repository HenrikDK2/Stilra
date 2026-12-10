//! The image a [`Painter`](super::Painter) commits, and how much of it a frame shows.

use crate::{Frame, Pixels, frame};

/// XRGB pixel at `(x, y)` for `seed`: diagonal colour ramps, so no row or column is
/// uniform and seeds differ by far more than filtering moves a channel.
pub fn pattern(x: i32, y: i32, seed: u8) -> u32 {
    let seed = i32::from(seed) * 85;
    let red = (x + seed) & 0xff;
    let green = (y * 2 + seed) & 0xff;
    let blue = (x + y + seed * 2) & 0xff;

    (red << 16 | green << 8 | blue) as u32
}

/// Share (0.0-1.0) of the pixels in the middle half of `content` (a window's
/// content rect) that show [`pattern`] `seed` within `tolerance` per channel.
pub fn shows(frame: &Frame, content: [i32; 4], seed: u8, tolerance: u8) -> f64 {
    let [x, y, w, h] = content;
    let area = [x + w / 4, y + h / 4, w / 2, h / 2];
    let (mut matching, mut total) = (0usize, 0usize);

    for (column, row, pixel) in frame.pixels(area) {
        let expected = frame::rgb(pattern(column - x, row - y, seed));
        matching += usize::from(frame::distance(pixel, expected) <= tolerance);
        total += 1;
    }

    matching as f64 / total.max(1) as f64
}
