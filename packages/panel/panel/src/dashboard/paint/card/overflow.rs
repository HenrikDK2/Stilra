//! Scroll cues of an overflowing detail list.

use super::{Content, Painter, Rect};

/// Stripes and their height in the soft edge of an overflowing list.
const FADE: i32 = 6;
const FADE_STEP: i32 = 2;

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

        self.brush(&mut content.text, theme).scroll_thumb(
            track,
            overflow.above,
            overflow.above + overflow.below,
        );

        // Edge fades: stripes of the card colour that thin out towards the list.
        let bottom = track.bottom();
        let top = track.y;
        let card = theme.card;

        for stripe in 0..FADE {
            let mut color = card;
            color.alpha =
                (u32::from(color.alpha) * (FADE - stripe) as u32 / (FADE + 1) as u32) as u8;

            if overflow.below > 0 {
                let y = bottom - 1 - stripe * FADE_STEP;
                self.round(
                    Rect::new(rect.x + 6, y, rect.width - 20, FADE_STEP),
                    0,
                    color,
                    0,
                );
            }

            if overflow.above > 0 {
                let y = top + stripe * FADE_STEP;
                self.round(
                    Rect::new(rect.x + 6, y, rect.width - 20, FADE_STEP),
                    0,
                    color,
                    0,
                );
            }
        }
    }
}
