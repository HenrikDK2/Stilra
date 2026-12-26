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
            let a: std::collections::BTreeMap<_, _> =
                before.pixels(rect).map(|(x, y, p)| ((x, y), p)).collect();
            let b: std::collections::BTreeMap<_, _> =
                after.pixels(rect).map(|(x, y, p)| ((x, y), p)).collect();
            let expected = if a.keys().eq(b.keys()) {
                a.iter()
                    .map(|(pos, p)| distance(*p, b[pos]))
                    .max()
                    .unwrap_or(0)
            } else {
                u8::MAX
            };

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

/// A frame that answers through the trait's own versions, one pixel after another.
struct Plain<'a>(&'a Frame);

impl Pixels for Plain<'_> {
    fn pixels(&self, rect: Rect) -> impl Iterator<Item = (i32, i32, [u8; 3])> {
        self.0.pixels(rect)
    }
}

#[test]
fn frame_queries_answer_like_the_plain_ones() {
    let mut frame = blank();
    // Runs of equal pixels, steps around the tolerance, and alpha that must not matter.
    for (index, byte) in frame.bgra.iter_mut().enumerate() {
        *byte = [40, 40, 40, 43, 44, 90][index / 12 % 6] + (index % 7 == 3) as u8;
    }
    let plain = Plain(&frame);
    let (w, h) = (frame.width as i32, frame.height as i32);
    let mut counts = std::collections::BTreeSet::new();

    for rect in [[0, 0, w, h], [-3, 1, w, h], [2, 1, 3, 2], [w, h, 4, 4]] {
        for tolerance in [0, 1, 3, 4, 255] {
            for color in [[40; 3], [43, 40, 41], [90; 3], [0; 3]] {
                let case = format!("{rect:?} {color:?} within {tolerance}");
                let count = frame.count(rect, color, tolerance);
                assert_eq!(count, plain.count(rect, color, tolerance), "{case}");
                let uniform = frame.uniform(rect, color, tolerance);
                assert_eq!(uniform, plain.uniform(rect, color, tolerance), "{case}");
                let rows = frame.rows_with_run(rect, color, tolerance, 3);
                assert_eq!(
                    rows,
                    plain.rows_with_run(rect, color, tolerance, 3),
                    "{case}"
                );
                counts.insert(count);
            }
        }
    }

    assert!(
        counts.len() > 5,
        "the frame tells the queries apart: {counts:?}"
    );
}

#[test]
fn resize_preserves_coordinates_and_detects_trailing_pixels() {
    let frame = blank();
    let mut other = Frame {
        width: 4,
        height: 5,
        bgra: vec![0; 80],
    };
    other.bgra[4 * 4] = 23;
    assert_eq!(max_difference(&frame, &other, [0, 1, 1, 1]), 23);
    assert_eq!(whole_difference(&frame, &other), 255);
    assert_eq!(whole_difference(&other, &frame), 255);
}
