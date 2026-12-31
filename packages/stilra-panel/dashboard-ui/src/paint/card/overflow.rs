//! Scroll cues of an overflowing detail list.

use super::{Painter, Rect};

/// A thin scrollbar and soft edges that say more rows wait above or below.
pub(super) fn overflow_marks<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    rect: Rect,
    overflow: &panel_dashboard::drawer::Overflow,
) {
    let theme = content.theme;
    let track = overflow.track;
    let max = overflow.above + overflow.below;
    let mut brush = painter.widgets(content.text, theme);

    brush.scroll_thumb(track, overflow.above, max);
    brush.scroll_shadows(
        Rect::new(rect.x + 6, track.y, rect.width - 20, track.height),
        overflow.above,
        max,
    );
}
