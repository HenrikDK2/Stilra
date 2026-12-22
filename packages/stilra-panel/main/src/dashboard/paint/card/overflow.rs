//! Scroll cues of an overflowing detail list.

use super::{Content, Painter, Rect};

/// A thin scrollbar and soft edges that say more rows wait above or below.
pub(super) fn overflow_marks(
    painter: &mut Painter,
    content: &mut Content,
    rect: Rect,
    overflow: &crate::dashboard::drawer::Overflow,
) {
    let theme = &content.config.theme;
    let track = overflow.track;
    let max = overflow.above + overflow.below;
    let mut brush = painter.widgets(&mut content.text, theme);

    brush.scroll_thumb(track, overflow.above, max);
    brush.scroll_shadows(
        Rect::new(rect.x + 6, track.y, rect.width - 20, track.height),
        overflow.above,
        max,
    );
}
