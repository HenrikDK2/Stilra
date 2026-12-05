//! Merges damage rectangles into fewer, larger ones.
//!
//! The GPU pays per draw and per copy, not per pixel: a hundred terminal line
//! rects cost far more as a hundred scissored draws than as one bounding box.
//! Self-contained (no wm state); a candidate for extraction.
use wm_core::layout::Rect;

/// How much larger than the rects it covers a merged box may grow, as a
/// fraction `numerator / denominator` of the covered area.
#[derive(Clone, Copy)]
pub(super) struct Slack {
    pub numerator: i64,
    pub denominator: i64,
}

/// Output damage: repainting a few undamaged pixels is cheaper than a draw.
pub(super) const PAINT: Slack = Slack {
    numerator: 2,
    denominator: 1,
};

/// Texture uploads: every merged pixel is copied twice, so merge only rects
/// that tile their box (adjacent rows of one span).
pub(super) const UPLOAD: Slack = Slack {
    numerator: 1,
    denominator: 1,
};

/// Replaces `out` with `rects` merged in order: each rect joins the current
/// box while the box stays within `slack` of the area it covers; otherwise
/// it starts a new box. Damage lists run top to bottom, so neighbours merge.
///
/// For example, rows (0, 0, 8, 1) and (0, 1, 8, 1) become (0, 0, 8, 2);
/// (0, 0, 8, 1) and (0, 100, 8, 1) stay apart.
pub(super) fn coalesce(rects: impl IntoIterator<Item = Rect>, slack: Slack, out: &mut Vec<Rect>) {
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
}

fn area(rect: Rect) -> i64 {
    i64::from(rect.w) * i64::from(rect.h)
}
