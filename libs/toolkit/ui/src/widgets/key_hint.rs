use super::{Badge, Brush};
use crate::{Rect, text::Style};

/// A key glyph with the action it triggers, on a small pill ("↵ Open").
///
/// ```ignore
/// KeyHint::new(area, "↵", "Open").paint(brush);
/// ```
#[derive(Clone, Copy)]
pub struct KeyHint<'a> {
    area: Rect,
    key: &'a str,
    verb: &'a str,
}

impl<'a> KeyHint<'a> {
    pub const HEIGHT: i32 = 24;

    pub fn new(area: Rect, key: &'a str, verb: &'a str) -> Self {
        Self { area, key, verb }
    }

    const KEY: Style = Style::new(15, 500);
    const VERB: Style = Style::new(13, 500);
    const PAD: i32 = 8;
    const GAP: i32 = 4;

    fn span(brush: &mut Brush, value: &str, style: Style) -> i32 {
        let scale = brush.painter.scale();
        brush
            .text
            .label(value, style, Self::HEIGHT, scale)
            .map_or(0, |label| scale.logical_ceil(label.width()))
    }

    /// Natural width at the current display scale, including glyph margins.
    pub fn width(brush: &mut Brush, key: &str, verb: &str) -> i32 {
        Self::PAD * 2
            + Self::span(brush, key, Self::KEY)
            + Self::GAP
            + Self::span(brush, verb, Self::VERB)
    }

    pub fn paint(self, brush: &mut Brush) {
        let area = self.area;
        let theme = brush.theme;
        Badge::new(area, "")
            .tint(theme.card, theme.text1)
            .paint(brush);
        let key = Rect::new(
            area.x + Self::PAD,
            area.y,
            Self::span(brush, self.key, Self::KEY),
            area.height,
        );
        brush.label(self.key, Self::KEY, key, theme.text1);
        let x = key.right() + Self::GAP;
        let verb = Rect::new(x, area.y, area.right() - Self::PAD - x, area.height);
        brush.label_left(self.verb, Self::VERB, verb, theme.text2);
    }
}
