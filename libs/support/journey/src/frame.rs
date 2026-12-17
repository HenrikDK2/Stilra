//! Numeric frame assertions: looks are checked through pixels, with tolerances.
//!
//! Tolerances are per channel (0-255) and calibrated on lavapipe: exact colours for
//! flat fills, a few steps where filtering, blending or text anti-aliasing applies.

pub use stilra_wm_control::Frame;

/// `[x, y, w, h]` in output pixels.
pub type Rect = [i32; 4];

/// Largest per-channel difference between two colours.
pub fn distance(first: [u8; 3], second: [u8; 3]) -> u8 {
    first[0]
        .abs_diff(second[0])
        .max(first[1].abs_diff(second[1]))
        .max(first[2].abs_diff(second[2]))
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

/// Clipped BGRA rows, with the position of each row's first pixel.
fn rows(frame: &Frame, [x, y, w, h]: Rect) -> impl Iterator<Item = (i32, i32, &[[u8; 4]])> {
    let (width, height) = (frame.width as i32, frame.height as i32);
    let (left, top) = (x.clamp(0, width), y.clamp(0, height));
    let (right, bottom) = ((x + w).clamp(0, width), (y + h).clamp(0, height));

    (top..bottom).map(move |row| {
        let start = row as usize * frame.width * 4;
        let line = &frame.bgra[start + left as usize * 4..start + right as usize * 4];
        (left, row, line.as_chunks::<4>().0)
    })
}

impl Pixels for Frame {
    fn pixels(&self, rect: Rect) -> impl Iterator<Item = (i32, i32, [u8; 3])> {
        rows(self, rect).flat_map(|(left, row, quads)| {
            (left..)
                .zip(quads)
                .map(move |(column, &[blue, green, red, _])| (column, row, [red, green, blue]))
        })
    }

    // Plain loops: the generic iterator version costs ~20 ms per full frame at the
    // test profile's opt-level, and trail checks scan every frame.
    fn rows_with_run(&self, rect: Rect, color: [u8; 3], tolerance: u8, run: usize) -> Vec<i32> {
        let [red, green, blue] = color;
        let mut matches = Vec::new();

        for (_, row, quads) in rows(self, rect) {
            let mut length = 0;

            for &[b, g, r, _] in quads {
                let near = r.abs_diff(red) <= tolerance
                    && g.abs_diff(green) <= tolerance
                    && b.abs_diff(blue) <= tolerance;
                length = if near { length + 1 } else { 0 };

                if length >= run {
                    matches.push(row);
                    break;
                }
            }
        }

        matches
    }
}

fn bgra_distance([b, g, r, _]: [u8; 4], [blue, green, red, _]: [u8; 4]) -> u8 {
    distance([r, g, b], [red, green, blue])
}

/// Equal-width frames clip to matching column ranges. A row with only alpha
/// changes still needs the RGB check.
fn differing_rows<'a>(
    before: &'a Frame,
    after: &'a Frame,
    rect: Rect,
) -> impl Iterator<Item = (i32, &'a [[u8; 4]], &'a [[u8; 4]])> {
    debug_assert_eq!(before.width, after.width);
    rows(before, rect)
        .zip(rows(after, rect))
        .filter_map(|((_, y, old), (_, _, new))| (old != new).then_some((y, old, new)))
}

/// Whether [`max_difference`] exceeds `tolerance`, stopping at the first such pixel.
pub fn differs(before: &Frame, after: &Frame, rect: Rect, tolerance: u8) -> bool {
    if before.width != after.width {
        return max_difference(before, after, rect) > tolerance;
    }

    differing_rows(before, after, rect).any(|(_, old, new)| {
        old.iter()
            .zip(new)
            .any(|(&a, &b)| bgra_distance(a, b) > tolerance)
    })
}

/// Largest per-channel difference between `before` and `after` inside `rect`.
pub fn max_difference(before: &Frame, after: &Frame, rect: Rect) -> u8 {
    // Different widths can clip rows differently. Preserve the flattened pairing.
    if before.width != after.width {
        return before
            .pixels(rect)
            .zip(after.pixels(rect))
            .map(|((_, _, first), (_, _, second))| distance(first, second))
            .max()
            .unwrap_or(0);
    }

    let mut largest = 0;
    for (_, old, new) in differing_rows(before, after, rect) {
        for (&a, &b) in old.iter().zip(new) {
            largest = largest.max(bgra_distance(a, b));
        }
    }

    largest
}

/// Largest per-channel difference between `before` and `after` over the whole frame.
pub fn whole_difference(before: &Frame, after: &Frame) -> u8 {
    max_difference(
        before,
        after,
        [0, 0, before.width as i32, before.height as i32],
    )
}

/// Pixels of `rect` that differ from its own backdrop (sampled just inside its corner).
pub fn ink(frame: &Frame, [x, y, w, h]: Rect) -> usize {
    let backdrop = frame.rgb((x + 2) as usize, (y + 2) as usize);

    (w * h) as usize - frame.count([x, y, w, h], backdrop, 14)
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
    let rect = [0, 0, before.width as i32, before.height as i32];

    // Only the first and last differing pixels in each row affect the bounds.
    for (y, old, new) in differing_rows(before, after, rect) {
        let differs = |(&a, &b)| bgra_distance(a, b) > tolerance;
        let mut pairs = old.iter().zip(new);
        let Some(first) = pairs.clone().position(differs) else {
            continue;
        };
        let last = pairs.rposition(differs).expect("a differing pixel");
        let (first, last) = (first as i32, last as i32);
        let [left, _, right, bottom] = bounds.get_or_insert([first, y, last, y]);
        *left = (*left).min(first);
        *right = (*right).max(last);
        *bottom = y;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn blank() -> Frame {
        Frame {
            width: 5,
            height: 4,
            bgra: vec![0; 5 * 4 * 4],
        }
    }

    #[test]
    fn comparisons_ignore_alpha_and_clip_to_the_requested_region() {
        let before = blank();
        let mut after = blank();
        after.bgra[3] = 255;
        assert_eq!(changed(&before, &after, 0), None);
        assert_eq!(max_difference(&before, &after, [0, 0, 5, 4]), 0);

        let pixels = after.bgra.as_chunks_mut::<4>().0;
        pixels[6][0] = 3;
        pixels[8][1] = 7;
        assert_eq!(changed(&before, &after, 2), Some([1, 1, 3, 1]));
        let pixels = after.bgra.as_chunks_mut::<4>().0;
        pixels[19][2] = 5;
        assert_eq!(changed(&before, &after, 2), Some([1, 1, 4, 3]));
        assert_eq!(changed(&before, &after, 3), Some([3, 1, 2, 3]));
        assert_eq!(changed(&before, &after, 5), Some([3, 1, 1, 1]));
        assert_eq!(changed(&before, &after, 7), None);
        assert_eq!(max_difference(&before, &after, [-1, -1, 4, 3]), 3);
        assert_eq!(max_difference(&before, &after, [2, 1, 5, 5]), 7);
        assert_eq!(max_difference(&before, &after, [4, 3, 2, 2]), 5);
        assert_eq!(max_difference(&before, &after, [5, 0, 3, 4]), 0);
    }

    #[test]
    fn threshold_matches_the_full_scan_even_with_different_clipping() {
        let before = blank();

        for (width, height) in [(5, 4), (4, 5), (5, 2)] {
            let mut after = Frame {
                width,
                height,
                bgra: vec![0; width * height * 4],
            };
            after.bgra[3] = 255;
            after.bgra[12] = 6;
            after.bgra[width * height * 4 - 3] = 17;
            for rect in [[0, 0, 5, 4], [-2, -2, 4, 4], [3, 0, 2, 4], [5, 0, 2, 1]] {
                let expected = before
                    .pixels(rect)
                    .zip(after.pixels(rect))
                    .map(|((_, _, a), (_, _, b))| distance(a, b))
                    .max()
                    .unwrap_or(0);
                assert_eq!(max_difference(&before, &after, rect), expected);
                for tolerance in [0, 5, 6, 16, 17, 255] {
                    assert_eq!(
                        differs(&before, &after, rect, tolerance),
                        expected > tolerance
                    );
                }
            }
        }
    }
}
