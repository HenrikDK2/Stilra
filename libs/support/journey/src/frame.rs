//! Numeric frame assertions: looks are checked through pixels, with tolerances.
//!
//! Tolerances are per channel (0-255) and calibrated on lavapipe: exact colours for
//! flat fills, a few steps where filtering, blending or text anti-aliasing applies.

pub use wm::testing::Frame;

/// `[x, y, w, h]` in output pixels.
pub type Rect = [i32; 4];

/// Largest per-channel difference between two colours.
pub fn distance(a: [u8; 3], b: [u8; 3]) -> u8 {
    (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0)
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

        (top..bottom).flat_map(move |row| {
            (left..right).map(move |column| {
                (column, row, self.rgb(column as usize, row as usize))
            })
        })
    }
}

/// Largest per-channel difference between `a` and `b` inside `rect`.
pub fn max_difference(a: &Frame, b: &Frame, rect: Rect) -> u8 {
    a.pixels(rect)
        .zip(b.pixels(rect))
        .map(|((_, _, first), (_, _, second))| distance(first, second))
        .max()
        .unwrap_or(0)
}

/// Bounding box of the pixels that differ by more than `tolerance`: the damage
/// between two frames, `None` when they match.
pub fn changed(a: &Frame, b: &Frame, tolerance: u8) -> Option<Rect> {
    assert_eq!((a.width, a.height), (b.width, b.height), "frame sizes differ");
    let full = [0, 0, a.width as i32, a.height as i32];
    let mut bounds: Option<[i32; 4]> = None;

    for ((x, y, first), (_, _, second)) in a.pixels(full).zip(b.pixels(full)) {
        if distance(first, second) > tolerance {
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
