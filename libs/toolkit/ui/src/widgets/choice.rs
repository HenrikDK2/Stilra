use super::{BUTTON, Brush};
use crate::{Rect, interact::State, text::Style};

const SMALL: Style = Style::new(12, 500);

/// Tab with a soft pill highlight while selected.
///
/// ```
/// use stilra_ui::Rect;
/// use stilra_ui::widgets::Tab;
///
/// let tab = Tab::new(Rect::new(0, 0, 80, 28), "Windows");
/// assert_eq!(tab.rect().width, 80);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Tab<'a> {
    rect: Rect,
    label: &'a str,
}

impl<'a> Tab<'a> {
    pub fn new(rect: Rect, label: &'a str) -> Self {
        Self { rect, label }
    }

    pub fn rect(&self) -> Rect {
        self.rect
    }

    pub fn paint(&self, brush: &mut Brush, state: State) {
        let theme = brush.theme;

        if state.selected {
            brush.painter.fill(self.rect, 10, theme.soft);
        } else if state.hover && !state.disabled {
            brush.painter.hover(self.rect, 10, theme);
        }

        let ink = match (state.disabled, state.selected) {
            (true, _) => theme.text3,
            (false, true) => theme.accent_text,
            (false, false) => theme.text2,
        };

        brush
            .painter
            .caption(brush.text, self.label, BUTTON, self.rect, ink);

        if state.focus {
            brush.painter.focus_ring(self.rect, 10, theme);
        }
    }
}

/// Equal-width cells of a segmented control with `count` segments.
///
/// ```
/// use stilra_ui::Rect;
/// use stilra_ui::widgets::segments;
///
/// assert_eq!(segments(Rect::new(0, 0, 90, 20), 3)[2].x, 60);
/// ```
pub fn segments(rect: Rect, count: usize) -> Vec<Rect> {
    let count = count.max(1) as i32;
    let width = rect.width / count;

    (0..count)
        .map(|index| Rect::new(rect.x + index * width, rect.y, width, rect.height))
        .collect()
}

/// Row of mutually exclusive segments.
///
/// ```
/// use stilra_ui::Rect;
/// use stilra_ui::widgets::Segmented;
///
/// let remember = Segmented::new(Rect::new(0, 0, 300, 28), &["Ask", "Always"], 0);
/// assert_eq!(remember.cells().len(), 2);
/// assert_eq!(remember.cells()[1].x, 150);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Segmented<'a> {
    rect: Rect,
    labels: &'a [&'a str],
    selected: usize,
}

impl<'a> Segmented<'a> {
    pub fn new(rect: Rect, labels: &'a [&'a str], selected: usize) -> Self {
        Self {
            rect,
            labels,
            selected,
        }
    }

    /// Equal-width hit areas, one per label.
    pub fn cells(&self) -> Vec<Rect> {
        segments(self.rect, self.labels.len())
    }

    /// `focus` is the segment with keyboard focus.
    pub fn paint(&self, brush: &mut Brush, focus: Option<usize>) {
        let theme = brush.theme;

        brush.painter.fill(self.rect, 9, theme.card);
        brush.painter.ring(self.rect, 9, 1, theme.border);

        for (index, (label, cell)) in self.labels.iter().zip(self.cells()).enumerate() {
            let on = index == self.selected;

            if on {
                brush.painter.fill(cell.inset(2), 7, theme.soft);
                brush.painter.ring(cell.inset(2), 7, 2, theme.accent);
            }

            let ink = if on { theme.text1 } else { theme.text2 };

            brush.painter.caption(brush.text, label, SMALL, cell, ink);

            if focus == Some(index) {
                brush.painter.focus_ring(cell, 8, theme);
            }
        }
    }
}
