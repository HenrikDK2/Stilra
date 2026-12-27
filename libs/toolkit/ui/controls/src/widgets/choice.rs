use super::{BUTTON, Brush};
use crate::{IconKind, Rect, interact::State, text::Style};

mod icons;

const SMALL: Style = Style::new(12, 500);

fn row_cell(area: Rect, offset: i32, width: i32) -> Rect {
    Rect::new(area.x + offset, area.y, width, area.height)
}

fn label_cells(area: Rect, count: usize, max_width: i32) -> impl Iterator<Item = Rect> {
    let width = max_width.min(area.width / count.max(1) as i32);

    (0..count).map(move |index| row_cell(area, width * index as i32, width))
}

/// Tab with a soft pill highlight while selected.
///
/// ```text
/// use stilra_ui_controls::Rect;
/// use stilra_ui_controls::widgets::Tab;
///
/// let tab = Tab::new(Rect::new(0, 0, 80, 28), "Windows");
/// assert_eq!(tab.rect().width, 80);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Tab<'a> {
    rect: Rect,
    label: &'a str,
    underline: bool,
    style: Option<Style>,
    tint: f32,
    selection: Option<f32>,
}

impl<'a> Tab<'a> {
    pub fn new(rect: Rect, label: &'a str) -> Self {
        Self {
            rect,
            label,
            underline: false,
            style: None,
            tint: 0.0,
            selection: None,
        }
    }

    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }

    pub fn pointer_tint(mut self, tint: f32) -> Self {
        self.tint = tint;
        self
    }

    /// Animate a pill's fill and ink together. Pointer hover recedes as
    /// selection grows, while a press remains visible on the selected tab.
    pub fn selection_amount(mut self, amount: f32) -> Self {
        self.selection = Some(amount.clamp(0., 1.));
        self
    }

    /// Use a context-specific label style for both selected and idle tabs.
    pub fn style(mut self, style: Style) -> Self {
        self.style = Some(style);
        self
    }

    pub fn rect(&self) -> Rect {
        self.rect
    }

    pub fn paint(&self, brush: &mut Brush, state: State) {
        self.paint_feedback(brush, state, None);
    }

    /// Draw a tab with a sampled pointer tint.
    pub fn paint_feedback(&self, brush: &mut Brush, state: State, tint: Option<f32>) {
        let theme = brush.theme;

        let selection = self.selection.filter(|_| !self.underline);
        let mut hover = self.tint;
        if let Some(amount) = selection {
            brush.tint(self.rect, 10, theme.soft, amount);
            hover = ((self.tint - 0.65) / 0.35).clamp(0., 1.);
        }
        if !state.disabled {
            brush.tint(self.rect, 10, theme.hover, hover);
        }

        // The inset focus contour replaces the accent rule on an underlined
        // tab. Leave the strip's bottom divider clear at every output scale.
        let face = if self.underline && state.focus {
            self.rect.inset(3)
        } else {
            self.rect
        };
        if state.selected && self.underline && !state.focus {
            let line = Rect::new(self.rect.x, self.rect.bottom() - 2, self.rect.width, 2);
            brush.painter.line(line, theme.accent);
        } else if state.selected && selection.is_none() {
            brush.painter.fill(face, 10, theme.soft);
        }

        if !state.disabled {
            let legacy = if state.hover && !state.selected {
                1.0
            } else {
                0.0
            };
            let feedback = selection.map_or(legacy, |amount| self.tint * (1. - amount));
            brush.tint(self.rect, 10, theme.hover, tint.unwrap_or(feedback));
        }

        let ink = match (state.disabled, state.selected) {
            (true, _) => theme.text3,
            (false, active) => theme
                .text2
                .lerp(theme.accent_text, selection.unwrap_or(f32::from(active))),
        };

        let style = if let Some(style) = self.style {
            style
        } else if self.underline {
            Style::new(14, if state.selected { 600 } else { 400 })
        } else {
            BUTTON
        };
        brush
            .painter
            .caption(brush.text, self.label, style, self.rect, ink);

        if state.focus {
            let gap = if self.underline { 0 } else { 4 };
            brush.painter.focus_ring_gap(face, 10, gap, theme);
        }
    }
}

/// Equal-width cells of a segmented control with `count` segments.
///
/// ```text
/// use stilra_ui_controls::Rect;
/// use stilra_ui_controls::widgets::segments;
///
/// assert_eq!(segments(Rect::new(0, 0, 90, 20), 3)[2].x, 60);
/// ```
pub fn segments(rect: Rect, count: usize) -> Vec<Rect> {
    label_cells(rect, count.max(1), i32::MAX).collect()
}

/// Row of mutually exclusive labels or icons.
///
/// ```text
/// use stilra_ui_controls::Rect;
/// use stilra_ui_controls::widgets::Segmented;
///
/// let remember = Segmented::new(Rect::new(0, 0, 300, 28), &["Ask", "Always"], 0);
/// assert_eq!(remember.cells().len(), 2);
/// assert_eq!(remember.cells()[1].x, 150);
///
/// use stilra_ui_controls::IconKind;
/// let mut views = Segmented::icons([IconKind::List, IconKind::GridLauncher], 0);
/// let area = Rect::new(0, 0, 68, 32);
/// let segment = views.hit(area, 50, 16).unwrap();
/// views.select(segment, 0, true);
/// assert!(views.needs_frame());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Segmented<Items> {
    items: Items,
    selected: usize,
    slide: Option<(f32, u64)>,
}

impl<'a> Segmented<(Rect, &'a [&'a str])> {
    pub fn new(rect: Rect, labels: &'a [&'a str], selected: usize) -> Self {
        Self {
            items: (rect, labels),
            selected,
            slide: None,
        }
    }

    /// Equal-width hit areas, one per label.
    pub fn cells(&self) -> Vec<Rect> {
        let (rect, labels) = self.items;

        segments(rect, labels.len())
    }

    /// `focus` is the segment with keyboard focus.
    pub fn paint(&self, brush: &mut Brush, focus: Option<usize>) {
        self.paint_feedback(brush, focus, |_| 0.0);
    }

    pub fn paint_feedback(
        &self,
        brush: &mut Brush,
        focus: Option<usize>,
        tint: impl Fn(usize) -> f32,
    ) {
        let theme = brush.theme;
        let (rect, labels) = self.items;

        brush.painter.fill(rect, 9, theme.card);
        brush.painter.ring(rect, 9, 1, theme.border);

        let cells = label_cells(rect, labels.len(), i32::MAX);

        for (index, (label, cell)) in labels.iter().zip(cells).enumerate() {
            let on = index == self.selected;

            if on {
                brush.painter.fill(cell.inset(2), 7, theme.soft);
                brush.painter.ring(cell.inset(2), 7, 2, theme.accent);
            }

            brush.tint(cell.inset(2), 7, theme.hover, tint(index));
            let ink = if on { theme.text1 } else { theme.text2 };

            brush.painter.caption(brush.text, label, SMALL, cell, ink);

            if focus == Some(index) {
                brush.painter.focus_ring(cell, 8, theme);
            }
        }
    }
}

/// Underline tabs with shared paint and hit bounds.
///
/// ```text
/// use stilra_ui_controls::{Rect, widgets::Tabs};
/// let tabs = Tabs::new(Rect::new(0, 0, 400, 40), &["General", "Details"], 0);
/// assert_eq!(tabs.hit(115, 10), Some(1));
/// ```
pub struct Tabs<'a> {
    area: Rect,
    labels: &'a [&'a str],
    selected: usize,
}

impl<'a> Tabs<'a> {
    /// Underlined tabs at caller-provided hit bounds, with one continuous bottom rule.
    pub fn paint_strip(
        brush: &mut Brush,
        tabs: &[(Rect, &str)],
        selected: usize,
        focused: bool,
        tint: impl Fn(usize) -> f32,
    ) {
        let Some((first, _)) = tabs.first() else {
            return;
        };
        let right = tabs.last().map_or(first.right(), |(last, _)| last.right());
        brush.painter.line(
            Rect::new(first.x, first.bottom() - 1, right - first.x, 1),
            brush.theme.border,
        );
        for (index, &(rect, text)) in tabs.iter().enumerate() {
            Tab::new(rect, text)
                .underline()
                .pointer_tint(tint(index))
                .paint(
                    brush,
                    State {
                        selected: index == selected,
                        focus: focused && index == selected,
                        ..State::default()
                    },
                );
        }
    }

    pub fn new(area: Rect, labels: &'a [&'a str], selected: usize) -> Self {
        Self {
            area,
            labels,
            selected,
        }
    }

    fn cells(&self) -> impl Iterator<Item = Rect> {
        label_cells(self.area, self.labels.len(), 112)
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.cells().position(|cell| cell.contains(x, y))
    }

    pub fn paint(&self, brush: &mut Brush) {
        self.paint_feedback(brush, |_| 0.0);
    }

    pub fn paint_feedback(&self, brush: &mut Brush, tint: impl Fn(usize) -> f32) {
        for (index, (label, cell)) in self.labels.iter().zip(self.cells()).enumerate() {
            let state = State {
                selected: index == self.selected,
                ..State::default()
            };

            Tab::new(cell, label)
                .underline()
                .pointer_tint(tint(index))
                .paint(brush, state);
        }
    }
}

#[cfg(test)]
mod tests;
