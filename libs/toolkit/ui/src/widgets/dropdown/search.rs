use crate::{Rect, TextEdit, interact::State, text::Style};

use super::{Brush, Dropdown, Row};
use crate::widgets::TextField;

/// Search and scroll state for an anchored dropdown with optional section headings.
/// ```text
/// use stilra_ui::widgets::Dropdown;
/// let mut popup = Dropdown::scrolling(true);
/// popup.search().insert('a');
/// assert_eq!(popup.search().value(), "a");
/// ```
pub struct DropdownSearch {
    search: TextEdit,
    searchable: bool,
    first: usize,
    focused: Option<usize>,
}

const VISIBLE: usize = 6;
const ROW: i32 = 30;

impl DropdownSearch {
    pub(super) fn new(searchable: bool) -> Self {
        Self {
            search: TextEdit::default(),
            searchable,
            first: 0,
            focused: None,
        }
    }

    pub fn search(&mut self) -> &mut TextEdit {
        &mut self.search
    }

    pub fn matches(&self, label: &str) -> bool {
        self.search.value().is_empty()
            || label
                .to_lowercase()
                .contains(&self.search.value().to_lowercase())
    }

    pub fn searchable(&self) -> bool {
        self.searchable
    }

    pub fn reset(&mut self) {
        self.first = 0;
        self.focused = None;
    }

    pub fn scroll(&mut self, step: i32, count: usize) {
        self.first = self
            .first
            .saturating_add_signed(step as isize)
            .min(count.saturating_sub(VISIBLE));
        self.focused = None;
    }

    pub fn step(&mut self, direction: i32, enabled: &[bool]) {
        let next = match (self.focused, direction > 0) {
            (Some(index), true) => (index + 1..enabled.len()).find(|&index| enabled[index]),
            (Some(index), false) => (0..index).rev().find(|&index| enabled[index]),
            (None, true) => (self.first..enabled.len()).find(|&index| enabled[index]),
            (None, false) => (0..(self.first + VISIBLE).min(enabled.len()))
                .rev()
                .find(|&index| enabled[index]),
        };

        if let Some(index) = next {
            self.focused = Some(index);
            self.first = self.first.clamp((index + 1).saturating_sub(VISIBLE), index);
        }
    }

    pub fn focused(&self) -> Option<usize> {
        self.focused
    }

    pub fn bounds(&self, anchor: Rect, count: usize) -> Rect {
        let height = 16 + self.search_height() + ROW * count.clamp(1, VISIBLE) as i32;
        Dropdown::below(anchor, 4, height)
    }

    pub fn search_bounds(&self, bounds: Rect) -> Option<Rect> {
        self.searchable
            .then(|| Rect::new(bounds.x + 8, bounds.y + 8, bounds.width - 16, 30))
    }

    fn search_height(&self) -> i32 {
        if self.searchable { 38 } else { 0 }
    }

    fn row(&self, bounds: Rect, slot: usize) -> Rect {
        Rect::new(
            bounds.x + 8,
            bounds.y + 8 + self.search_height() + slot as i32 * ROW,
            bounds.width - 18,
            ROW,
        )
    }

    pub fn hit(&self, bounds: Rect, x: i32, y: i32) -> Option<usize> {
        (0..VISIBLE)
            .find(|&slot| self.row(bounds, slot).contains(x, y))
            .map(|slot| self.first + slot)
    }

    pub fn paint(&self, brush: &mut Brush, anchor: Rect, options: &[(&str, bool)], selected: &str) {
        self.paint_feedback(brush, anchor, options, selected, |_| 0.0);
    }

    pub fn paint_feedback(
        &self,
        brush: &mut Brush,
        anchor: Rect,
        options: &[(&str, bool)],
        selected: &str,
        tint: impl Fn(usize) -> f32,
    ) {
        let bounds = self.bounds(anchor, options.len());
        brush.popover_shadow(bounds, 12, 12);
        let card = crate::Rgba {
            alpha: 255,
            ..brush.theme.card
        };

        let background = Brush::solid_window_color(brush.theme, false);
        let fill = background.lerp(card, f32::from(brush.theme.card.alpha) / 255.);
        brush.frame(bounds, 12, fill, None);

        if let Some(field) = self.search_bounds(bounds) {
            TextField::new(field)
                .placeholder("Search")
                .paint(brush, &self.search, true);
        }

        if options.is_empty() {
            brush.label_left(
                "No matches",
                Style::new(13, 400),
                self.row(bounds, 0),
                brush.theme.text2,
            );
        }

        for (slot, (label, enabled)) in options.iter().skip(self.first).take(VISIBLE).enumerate() {
            let area = self.row(bounds, slot);

            if *enabled {
                brush.tint(area, 7, brush.theme.hover, tint(self.first + slot));
                Row::choice(area, label, slot)
                    .style(Style::new(14, 400))
                    .active(label == &selected)
                    .paint(
                        brush,
                        State {
                            focus: self.focused == Some(self.first + slot),
                            ..State::default()
                        },
                    );
            } else {
                brush.label_left(label, Style::new(12, 600), area.inset(6), brush.theme.text2);
            }
        }

        if options.len() > VISIBLE {
            let track = VISIBLE as i32 * ROW;
            let height = (track * VISIBLE as i32 / options.len() as i32).max(16);
            let y = self.row(bounds, 0).y
                + (track - height) * self.first as i32 / (options.len() - VISIBLE) as i32;
            brush.painter.fill(
                Rect::new(bounds.right() - 7, y, 3, height),
                1,
                brush.theme.text3,
            );
        }
    }
}
