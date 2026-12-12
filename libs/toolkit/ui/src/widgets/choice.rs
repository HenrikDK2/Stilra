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
    underline: bool,
    style: Option<Style>,
    tint: f32,
}

impl<'a> Tab<'a> {
    pub fn new(rect: Rect, label: &'a str) -> Self {
        Self {
            rect,
            label,
            underline: false,
            style: None,
            tint: 0.0,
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

        if !state.disabled {
            brush.tint(self.rect, 10, theme.hover, self.tint);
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
        } else if state.selected {
            brush.painter.fill(face, 10, theme.soft);
        }

        if !state.disabled {
            let legacy = if state.hover && !state.selected {
                1.0
            } else {
                0.0
            };
            brush.tint(self.rect, 10, theme.hover, tint.unwrap_or(legacy));
        }

        let ink = match (state.disabled, state.selected) {
            (true, _) => theme.text3,
            (false, true) => theme.accent_text,
            (false, false) => theme.text2,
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
/// use stilra_ui::Rect;
/// use stilra_ui::widgets::segments;
///
/// assert_eq!(segments(Rect::new(0, 0, 90, 20), 3)[2].x, 60);
/// ```
pub fn segments(rect: Rect, count: usize) -> Vec<Rect> {
    label_cells(rect, count.max(1), i32::MAX).collect()
}

/// Row of mutually exclusive labels or icons.
///
/// ```text
/// use stilra_ui::Rect;
/// use stilra_ui::widgets::Segmented;
///
/// let remember = Segmented::new(Rect::new(0, 0, 300, 28), &["Ask", "Always"], 0);
/// assert_eq!(remember.cells().len(), 2);
/// assert_eq!(remember.cells()[1].x, 150);
///
/// use stilra_ui::IconKind;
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
/// use stilra_ui::{Rect, widgets::Tabs};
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

#[test]
fn focused_tabs_leave_a_clear_gap_above_the_continuous_divider() {
    use crate::{Scale, Shapes, Text, Theme, Widgets};

    let mut text = Text::new("Inter", "monospace");
    let tabs = [
        (Rect::new(8, 8, 120, 32), "Devices"),
        (Rect::new(136, 8, 120, 32), "Applications"),
    ];
    let area = Rect::new(0, 0, 264, 48);
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let bounds = area.scaled(scale);
        for selected in 0..tabs.len() {
            let mut pixels = vec![0; (bounds.width * bounds.height) as usize];
            Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
                &mut pixels,
                area,
                scale,
                |brush| {
                    Tabs::paint_strip(brush, &tabs, selected, true, |_| 0.);
                },
            );
            let column = scale.physical(tabs[selected].0.center().0) as usize;
            let pixel = |y: i32| pixels[y as usize * bounds.width as usize + column];
            let line = scale.physical_span(tabs[0].0.bottom() - 1, 1).0;
            assert_ne!(pixel(line), 0);
            assert!((line - scale.physical(2)..line).all(|y| pixel(y) == 0));
            assert_ne!(pixel(line - scale.physical(3)), 0);
        }
    }
}
