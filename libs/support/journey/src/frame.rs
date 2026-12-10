//! Numeric frame assertions: looks are checked through pixels, with tolerances.
//!
//! Tolerances are per channel (0-255) and calibrated on lavapipe: exact colours for
//! flat fills, a few steps where filtering, blending or text anti-aliasing applies.

pub use wm::testing::Frame;

/// `[x, y, w, h]` in output pixels.
pub type Rect = [i32; 4];

/// Largest per-channel difference between two colours.
pub fn distance(first: [u8; 3], second: [u8; 3]) -> u8 {
    first
        .iter()
        .zip(second)
        .map(|(x, y)| x.abs_diff(y))
        .max()
        .unwrap_or(0)
}

/// `0xRRGGBB` as `[r, g, b]`.
pub fn rgb(hex: u32) -> [u8; 3] {
    let [_, r, g, b] = hex.to_be_bytes();
    [r, g, b]
}

/// Read-only pixel queries over one frame.
pub trait Pixels {
    /// The pixels of `rect`, clipped to the frame, row by row.
    fn pixels(&self, rect: Rect) -> impl Iterator<Item = (i32, i32, [u8; 3])>;

    /// Mean colour of `rect`.
    fn mean(&self, rect: Rect) -> [f64; 3] {
        let (mut sum, mut count) = ([0f64; 3], 0f64);

        for (_, _, pixel) in self.pixels(rect) {
            for (total, channel) in sum.iter_mut().zip(pixel) {
                *total += f64::from(channel);
            }

            count += 1.0;
        }

        assert!(count > 0.0, "empty region {rect:?}");

        sum.map(|total| total / count)
    }

    /// Pixels of `rect` within `tolerance` of `color`.
    fn count(&self, rect: Rect, color: [u8; 3], tolerance: u8) -> usize {
        self.pixels(rect)
            .filter(|&(_, _, pixel)| distance(pixel, color) <= tolerance)
            .count()
    }

    /// Whether every pixel of `rect` is within `tolerance` of `color`.
    fn uniform(&self, rect: Rect, color: [u8; 3], tolerance: u8) -> bool {
        self.pixels(rect)
            .all(|(_, _, pixel)| distance(pixel, color) <= tolerance)
    }

    /// Rows of `rect` holding a horizontal run of at least `run` pixels of `color`.
    fn rows_with_run(&self, rect: Rect, color: [u8; 3], tolerance: u8, run: usize) -> Vec<i32> {
        let mut rows = Vec::new();
        let (mut row, mut length, mut found) = (i32::MIN, 0, false);

        for (_, y, pixel) in self.pixels(rect) {
            if y != row {
                (row, length, found) = (y, 0, false);
            }

            length = if distance(pixel, color) <= tolerance {
                length + 1
            } else {
                0
            };

            if length >= run && !found {
                found = true;
                rows.push(y);
            }
        }

        rows
    }
}

impl Pixels for Frame {
    fn pixels(&self, [x, y, w, h]: Rect) -> impl Iterator<Item = (i32, i32, [u8; 3])> {
        let (width, height) = (self.width as i32, self.height as i32);
        let (left, top) = (x.clamp(0, width), y.clamp(0, height));
        let (right, bottom) = ((x + w).clamp(0, width), (y + h).clamp(0, height));

        let stride = self.width * 4;

        // Row slices instead of `Frame::rgb`: full-frame scans run per test frame.
        (top..bottom).flat_map(move |row| {
            let start = row as usize * stride;
            let line = &self.bgra[start + left as usize * 4..start + right as usize * 4];
            let (quads, _) = line.as_chunks::<4>();

            (left..)
                .zip(quads)
                .map(move |(column, &[blue, green, red, _])| (column, row, [red, green, blue]))
        })
    }

    // Plain loops: the generic iterator version costs ~20 ms per full frame at the
    // test profile's opt-level, and trail checks scan every frame.
    fn rows_with_run(&self, rect: Rect, color: [u8; 3], tolerance: u8, run: usize) -> Vec<i32> {
        let [x, y, w, h] = rect;
        let (width, height) = (self.width as i32, self.height as i32);
        let (left, right) = (x.clamp(0, width) as usize, (x + w).clamp(0, width) as usize);
        let (top, bottom) = (y.clamp(0, height), (y + h).clamp(0, height));
        let [red, green, blue] = color;
        let mut rows = Vec::new();

        for row in top..bottom {
            let start = row as usize * self.width * 4;
            let (quads, _) = self.bgra[start + left * 4..start + right * 4].as_chunks::<4>();
            let mut length = 0;

            for &[b, g, r, _] in quads {
                let near = r.abs_diff(red) <= tolerance
                    && g.abs_diff(green) <= tolerance
                    && b.abs_diff(blue) <= tolerance;
                length = if near { length + 1 } else { 0 };

                if length >= run {
                    rows.push(row);
                    break;
                }
            }
        }

        rows
    }
}

/// Largest per-channel difference between `before` and `after` inside `rect`.
pub fn max_difference(before: &Frame, after: &Frame, rect: Rect) -> u8 {
    before
        .pixels(rect)
        .zip(after.pixels(rect))
        .map(|((_, _, first), (_, _, second))| distance(first, second))
        .max()
        .unwrap_or(0)
}

/// Bounding box of the pixels that differ by more than `tolerance`: the damage
/// between two frames, `None` when they match.
pub fn changed(before: &Frame, after: &Frame, tolerance: u8) -> Option<Rect> {
    assert_eq!(
        (before.width, before.height),
        (after.width, after.height),
        "frame sizes differ"
    );
    let mut bounds: Option<[i32; 4]> = None;
    let (first, _) = before.bgra.as_chunks::<4>();
    let (second, _) = after.bgra.as_chunks::<4>();

    // Plain loop over the BGRA buffers: see `rows_with_run`.
    for (index, (old, new)) in first.iter().zip(second).enumerate() {
        let differs = (0..3).any(|channel| old[channel].abs_diff(new[channel]) > tolerance);

        if differs {
            let (x, y) = ((index % before.width) as i32, (index / before.width) as i32);
            let [left, top, right, bottom] = bounds.get_or_insert([x, y, x, y]);
            *left = (*left).min(x);
            *top = (*top).min(y);
            *right = (*right).max(x);
            *bottom = (*bottom).max(y);
        }
    }

    bounds.map(|[left, top, right, bottom]| [left, top, right - left + 1, bottom - top + 1])
}

/// Groups sorted row numbers into inclusive `[first, last]` bands of adjacent rows.
pub fn bands(rows: &[i32]) -> Vec<[i32; 2]> {
    let mut bands: Vec<[i32; 2]> = Vec::new();

    for &row in rows {
        match bands.last_mut() {
            Some(band) if band[1] + 1 == row => band[1] = row,
            _ => bands.push([row, row]),
        }
    }

    bands
}
