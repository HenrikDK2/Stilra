use crate::{Rect, TextEdit, interact::State, text::Style};

use super::{Brush, Dropdown, Row};
use crate::widgets::ScrollWindow;
use crate::widgets::TextField;

/// Search and scroll state for an anchored dropdown with optional section headings.
/// ```text
/// use stilra_ui_lists::widgets::Dropdown;
/// let mut popup = Dropdown::scrolling(true);
/// popup.search().insert('a');
/// assert_eq!(popup.search().value(), "a");
/// ```
pub struct DropdownSearch {
    search: TextEdit,
    searchable: bool,
    window: ScrollWindow,
    focused: Option<usize>,
}

const VISIBLE: usize = 6;
const ROW: i32 = 30;

impl DropdownSearch {
    pub(super) fn new(searchable: bool) -> Self {
        Self {
            search: TextEdit::default(),
            searchable,
            window: ScrollWindow::new(ROW, VISIBLE, 0),
            focused: None,
        }
    }

    /// The pixel scroll: feed wheel frames, tick per frame, and request frames only while it
    /// animates. Call [`DropdownSearch::set_count`] whenever the option list changes.
    pub fn window_mut(&mut self) -> &mut ScrollWindow {
        &mut self.window
    }

    pub fn set_count(&mut self, count: usize) {
        self.window.set_count(count);

        if self.focused.is_some_and(|index| index >= count) {
            self.focused = None;
        }
    }

    /// Wheel or touchpad travel leaves the keyboard focus behind.
    pub fn clear_focus(&mut self) {
        self.focused = None;
    }

    fn list_top(&self, bounds: Rect) -> i32 {
        bounds.y + 8 + self.search_height()
    }

    /// Where rows scroll inside `bounds`; rows paint clipped to it.
    pub fn viewport(&self, bounds: Rect) -> Rect {
        Rect::new(
            bounds.x + 8,
            self.list_top(bounds),
            bounds.width - 18,
            VISIBLE as i32 * ROW,
        )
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
        self.window.jump_to_row(0);
        self.focused = None;
    }

    /// Moves the keyboard focus one enabled row and glides just far enough to show it.
    pub fn step(&mut self, direction: i32, enabled: &[bool], now: u64) {
        let len = enabled.len();
        let first = self.window.first().min(len);

        let next = match (self.focused, direction > 0) {
            (Some(index), true) => (index.saturating_add(1)..len).find(|&index| enabled[index]),
            (Some(index), false) => (0..index.min(len)).rev().find(|&index| enabled[index]),
            (None, true) => (first..len).find(|&index| enabled[index]),
            (None, false) => (0..first.saturating_add(VISIBLE).min(len))
                .rev()
                .find(|&index| enabled[index]),
        };

        if let Some(index) = next {
            self.focused = Some(index);
            self.window.reveal(index, now);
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

    fn row(&self, bounds: Rect, index: usize) -> Rect {
        Rect::new(
            bounds.x + 8,
            self.list_top(bounds) + self.window.row_top(index),
            bounds.width - 18,
            ROW,
        )
    }

    pub fn hit(&self, bounds: Rect, x: i32, y: i32) -> Option<usize> {
        let index = self.window.row_at(y - self.list_top(bounds))?;

        self.row(bounds, index)
            .contains(x, y)
            .then_some(index)
            .filter(|_| self.viewport(bounds).contains(x, y))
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

        let clip = brush.painter.clip();
        brush
            .painter
            .set_clip(clip.intersection(self.viewport(bounds)));
        let first = self.window.first();

        for index in self.window.visible() {
            let Some((label, enabled)) = options.get(index) else {
                break;
            };

            let area = self.row(bounds, index);

            if *enabled {
                brush.tint(area, 7, brush.theme.hover, tint(index));
                Row::choice(area, label, index - first)
                    .style(Style::new(14, 400))
                    .active(label == &selected)
                    .paint(
                        brush,
                        State {
                            focus: self.focused == Some(index),
                            ..State::default()
                        },
                    );
            } else {
                brush.label_left(label, Style::new(12, 600), area.inset(6), brush.theme.text2);
            }
        }

        brush.painter.set_clip(clip);

        if options.len() > VISIBLE {
            let track = VISIBLE as i32 * ROW;
            let height = (track * VISIBLE as i32 / options.len() as i32).max(16);
            let max = self.window.max().max(1);
            let y = self.list_top(bounds) + (track - height) * self.window.offset() / max;
            brush.painter.fill(
                Rect::new(bounds.right() - 7, y, 3, height),
                1,
                brush.theme.text3,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_handles_stale_focus_after_list_shrinks() {
        let mut search = DropdownSearch::new(true);
        search.set_count(5);
        search.focused = Some(4);
        search.step(-1, &[true, false], 0);
        assert_eq!(search.focused(), Some(0));
        search.focused = Some(4);
        search.step(1, &[], 0);
        assert_eq!(search.focused(), Some(4));
    }
}
