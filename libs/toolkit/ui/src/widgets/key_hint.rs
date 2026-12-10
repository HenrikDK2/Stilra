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

    pub fn paint(self, brush: &mut Brush) {
        let area = self.area;
        let theme = brush.theme;
        Badge::new(area, "")
            .tint(theme.card, theme.text1)
            .paint(brush);
        let key = Rect::new(area.x + 9, area.y, 16, area.height);
        brush.label_left(self.key, Style::new(15, 500), key, theme.text1);
        let verb = Rect::new(area.x + 28, area.y, area.width - 34, area.height);
        brush.label_left(self.verb, Style::new(13, 500), verb, theme.text2);
    }
}
