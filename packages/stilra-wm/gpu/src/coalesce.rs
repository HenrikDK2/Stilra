//! Merges damage rectangles into fewer, larger ones.
//!
//! Each scissored draw has a setup cost. Balance fewer draws against the
//! pixels repainted when damage regions are far apart.
//! Self-contained (no wm state); a candidate for extraction.
use wm_core_api::{damage::Damage, layout::Rect};

/// How much larger than the rects it covers a merged box may grow, as a
/// fraction `numerator / denominator` of the covered area.
#[derive(Clone, Copy)]
pub struct Slack {
    pub numerator: i64,
    pub denominator: i64,
}

/// Output damage: repainting a few undamaged pixels is cheaper than a draw.
pub const PAINT: Slack = Slack {
    numerator: 2,
    denominator: 1,
};

/// Texture uploads: every merged pixel is copied twice, so merge only rects
/// that tile their box (adjacent rows of one span).
pub const UPLOAD: Slack = Slack {
    numerator: 1,
    denominator: 1,
};

/// First merge `rects` in order: each rect joins the current
/// box while the box stays within `slack` of the area it covers; otherwise
/// it starts a new box. Uploads also fold repeated leading bands in `out`.
///
/// For example, rows (0, 0, 8, 1) and (0, 1, 8, 1) become (0, 0, 8, 2);
/// (0, 0, 8, 1) and (0, 100, 8, 1) stay apart.
pub fn coalesce(rects: impl IntoIterator<Item = Rect>, slack: Slack, out: &mut Vec<Rect>) {
    out.clear();

    let mut current: Option<(Rect, i64)> = None;

    for rect in rects {
        if rect.is_empty() {
            continue;
        }

        let Some((bounds, covered)) = current else {
            current = Some((rect, area(rect)));
            continue;
        };

        let merged = bounds.union(rect);
        let merged_covered = covered + area(rect);

        if area(merged) * slack.denominator <= merged_covered * slack.numerator {
            current = Some((merged, merged_covered));
        } else {
            out.push(bounds);
            current = Some((rect, area(rect)));
        }
    }

    out.extend(current.map(|(bounds, _)| bounds));

    if slack.numerator == slack.denominator && out.len() >= 4 && out[0].y == out[1].y {
        merge_bands(out);
    }
}

/// A row can have multiple disjoint spans. Join repeated rows vertically
/// without copying their gaps or moving any span across overlapping work.
fn merge_bands(out: &mut Vec<Rect>) {
    let columns = out.iter().take_while(|r| r.y == out[0].y).count();
    let (first, rest) = out.split_at_mut(columns);
    if rest.len() < columns
        || first
            .windows(2)
            .any(|p| p[0].x.saturating_add(p[0].w) > p[1].x)
    {
        return;
    }

    let mut consumed = columns;
    for band in rest.chunks_exact(columns) {
        if !first.iter().zip(band).all(|(top, next)| {
            top.x == next.x
                && top.w == next.w
                && top.y.checked_add(top.h) == Some(next.y)
                && top.h.checked_add(next.h).is_some()
        }) {
            break;
        }
        for (top, next) in first.iter_mut().zip(band) {
            top.h += next.h;
        }
        consumed += columns;
    }

    out.drain(columns..consumed);
}

/// Combine scene damage with repairs for the selected scanout image.
/// Repairs can repeat an earlier rectangle far from its place in the list.
/// Merge those repeats without bridging a large gap between windows.
pub fn paint(damage: &Damage, out: &mut Vec<Rect>) {
    // A merge may add up to 128 Ki pixels of net paint work. Separate
    // draws paint their overlap twice, so include it in both areas.
    // Keep the linear merge for fragmented damage and small updates.
    const MAX_EXTRA: i64 = 128 * 1024;
    if damage.iter().count() > 16 || !damage.iter().any(|r| area(r) > MAX_EXTRA) {
        coalesce(damage.iter(), PAINT, out);
        return;
    }

    out.clear();
    for mut rect in damage.iter() {
        let mut i = 0;
        while i < out.len() {
            let other = out[i];
            let both = area(rect) + area(other);
            let merged = rect.union(other);

            if area(merged) - both <= MAX_EXTRA.min(both) {
                rect = merged;
                out.swap_remove(i);
                // The larger box may now absorb earlier pieces.
                i = 0;
            } else {
                i += 1;
            }
        }

        out.push(rect);
    }
}

fn area(rect: Rect) -> i64 {
    i64::from(rect.w) * i64::from(rect.h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_bands_keep_exact_pixel_coverage_and_partial_tails() {
        let mut out = Vec::new();
        for columns in [2, 3, 4, 8] {
            let input = (0..64).map(|i| Rect::new(i % columns * 8, i / columns, 4, 1));
            coalesce(input.clone(), UPLOAD, &mut out);
            assert_eq!(out.len(), (columns + 64 % columns) as usize);

            let mut expected: Vec<_> = (0..columns)
                .map(|column| Rect::new(column * 8, 0, 4, 64 / columns))
                .collect();
            expected.extend(input.skip((64 / columns * columns) as usize));
            assert_eq!(out, expected);
        }
    }

    #[test]
    fn upload_bands_stop_at_changed_spans_or_missing_rows() {
        let left = Rect::new(0, 0, 8, 1);
        let right = Rect::new(64, 0, 8, 1);
        let mut out = Vec::new();
        for change in [Rect::new(64, 2, 8, 1), Rect::new(64, 1, 7, 1)] {
            let input = [left, right, Rect::new(0, 1, 8, 1), change];
            coalesce(input, UPLOAD, &mut out);
            assert_eq!(out, input);
        }
    }

    #[test]
    fn repair_merges_repeated_damage_without_bridging_large_gaps() {
        let left = Rect::new(0, 0, 512, 1024);
        let mut out = Vec::new();

        for gap in [128, 129] {
            let right = Rect::new(512 + gap, 0, 512, 1024);
            let mut damage = Damage::new(2048, 1024);
            damage.add(Rect::new(0, 0, 512, 768));
            damage.add(right);
            damage.add(left);
            paint(&damage, &mut out);

            // One more column would exceed the 128 Ki pixel budget.
            if gap == 128 {
                assert_eq!(out, [left.union(right)]);
            } else {
                assert_eq!(out.len(), 2);
                assert!(out.contains(&left) && out.contains(&right));
            }
        }
    }

    #[test]
    fn fragmented_damage_keeps_linear_merge_and_complete_coverage() {
        let mut damage = Damage::new(5120, 1440);
        damage.add(Rect::new(0, 0, 512, 1024));
        damage.add(Rect::new(641, 0, 512, 1024));
        let mut out = Vec::new();
        let mut expected = Vec::new();

        for i in 2..64 {
            damage.add(Rect::new(i * 64, 1300, 4, 4));
            if damage.iter().count() > 16 {
                paint(&damage, &mut out);
                coalesce(damage.iter(), PAINT, &mut expected);
                assert_eq!(out, expected);
                assert!(damage.iter().all(|r| out.iter().any(|b| r.clip(*b) == r)));
            }
        }
    }
}
