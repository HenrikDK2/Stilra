//! Scroll cues of an overflowing detail list.

use super::{Content, Painter, Rect};

impl Painter<'_> {
    /// A thin scrollbar and soft edges that say more rows wait above or below.
    pub(super) fn overflow_marks(
        &mut self,
        content: &mut Content,
        rect: Rect,
        overflow: &crate::drawer::Overflow,
    ) {
        let theme = &content.config.theme;
        let track = overflow.track;
        let max = overflow.above + overflow.below;
        let mut brush = self.brush(&mut content.text, theme);

        brush.scroll_thumb(track, overflow.above, max);
        brush.scroll_shadows(
            Rect::new(rect.x + 6, track.y, rect.width - 20, track.height),
            overflow.above,
            max,
        );
    }
}
