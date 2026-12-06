use super::{Brush, Button, Row};
use crate::{IconKind, Rect, interact::State, text::Style};

mod search;
pub use search::DropdownSearch;

/// A choice button and its anchored list. The caller supplies the value and focused item.
/// ```
/// use stilra_ui::{Rect, widgets::Dropdown};
/// let menu = Dropdown::new(Rect::new(0, 0, 200, 36), 2);
/// assert_eq!(menu.options(0).count(), 2);
/// ```
#[derive(Clone, Copy)]
pub struct Dropdown {
    anchor: Rect,
    count: usize,
}

impl Dropdown {
    const PAGE: usize = 4;

    pub fn new(anchor: Rect, count: usize) -> Self {
        Self { anchor, count }
    }

    pub fn options(self, focused: usize) -> impl Iterator<Item = (usize, Rect)> {
        let first = focused / Self::PAGE * Self::PAGE;
        (first..self.count.min(first + Self::PAGE))
            .enumerate()
            .map(move |(slot, index)| {
                (
                    index,
                    self.anchor
                        .offset(0, self.anchor.height * (slot as i32 + 1)),
                )
            })
    }

    pub fn paint(&self, brush: &mut Brush, label: &str, state: State) {
        let theme = brush.theme;
        let mut text = self.anchor.inset(8);

        if self.count > 1 {
            Button::tile(self.anchor, theme.card)
                .radius(8)
                .focus_gap(0)
                .paint(brush, state);
            let arrow = Rect::new(
                self.anchor.right() - 28,
                self.anchor.y,
                20,
                self.anchor.height,
            );
            brush
                .painter
                .glyph(1, IconKind::ChevronDown, arrow, 13, theme.text2);
            text.width = (text.width - 24).max(0);
        }

        brush.label_left(label, Style::new(14, 400), text, theme.text2);
    }

    pub fn paint_options<'a>(
        &self,
        brush: &mut Brush,
        focused: usize,
        label: impl Fn(usize) -> &'a str,
    ) {
        for (index, area) in self.options(focused) {
            brush.painter.fill(area, 8, brush.theme.card);
            Row::new(area, label(index))
                .style(Style::new(15, 550))
                .paint(
                    brush,
                    State {
                        focus: focused == index,
                        ..State::default()
                    },
                );
        }
    }
}
