use crate::{Rect, TextEdit, interact::State, text::Style};

use super::{Brush, Button, Kind, TextField};

/// One line of form feedback with a themed error state.
/// ```
/// # use stilra_ui::{Brush, Rect, widgets::FormNotice};
/// # fn draw(brush: &mut Brush, row: Rect) {
/// FormNotice::Error("Try again.").paint(brush, row);
/// # }
/// ```
pub enum FormNotice<'a> {
    Info(&'a str),
    Error(&'a str),
}

impl FormNotice<'_> {
    pub fn paint(self, brush: &mut Brush, row: Rect) {
        let (label, color) = match self {
            Self::Info(label) => (label, brush.theme.text2),
            Self::Error(label) => (label, brush.theme.danger),
        };

        brush.label_left(label, Style::new(13, 500), row, color);
    }
}

/// Label and input with consistent spacing in a form.
///
/// ```text
/// use stilra_ui::{Rect, widgets::LabeledInput};
/// let field = LabeledInput::new(Rect::new(0, 0, 300, 56), "Username");
/// assert_eq!(field.input().height, 36);
/// ```
pub struct LabeledInput<'a> {
    row: Rect,
    label: &'a str,
}

impl<'a> LabeledInput<'a> {
    pub fn new(row: Rect, label: &'a str) -> Self {
        Self { row, label }
    }

    pub fn input(&self) -> Rect {
        Rect::new(
            self.row.x,
            self.row.y + 20,
            self.row.width,
            (self.row.height - 20).max(0),
        )
    }

    pub fn paint_label(&self, brush: &mut Brush) {
        let label = Rect {
            height: 18,
            ..self.row
        };

        brush.label_left(self.label, Style::new(13, 500), label, brush.theme.text2);
    }

    pub fn paint_text(
        &self,
        brush: &mut Brush,
        edit: &TextEdit<impl crate::TextStorage>,
        focused: bool,
    ) {
        self.paint_label(brush);
        TextField::new(self.input()).paint(brush, edit, focused);
    }

    pub fn paint_secret(
        &self,
        brush: &mut Brush,
        edit: &TextEdit<impl crate::TextStorage>,
        echo: bool,
        error: bool,
        focused: bool,
    ) {
        self.paint_label(brush);
        TextField::authentication(self.input(), echo)
            .error(error)
            .paint(brush, edit, focused);
    }
}

/// A row of evenly spaced buttons with shared paint and hit bounds.
///
/// ```text
/// use stilra_ui::{Rect, widgets::ButtonStrip};
/// let buttons = ButtonStrip::new(Rect::new(0, 0, 200, 30), 2);
/// assert_eq!(buttons.hit(120, 10), Some(1));
/// ```
#[derive(Clone, Copy)]
pub struct ButtonStrip {
    area: Rect,
    count: usize,
}

impl ButtonStrip {
    pub fn new(area: Rect, count: usize) -> Self {
        Self { area, count }
    }

    /// Limit action widths and align the strip with the trailing edge.
    pub fn trailing(mut self, width: i32) -> Self {
        let width = self.area.width.min((width + 4) * self.count as i32);
        self.area.x = self.area.right() - width;
        self.area.width = width;

        self
    }

    pub fn button(self, index: usize) -> Rect {
        let stride = self.area.width / self.count.max(1) as i32;
        Rect::new(
            self.area.x + stride * index as i32,
            self.area.y,
            (stride - 4).max(0),
            self.area.height,
        )
    }

    pub fn hit(self, x: i32, y: i32) -> Option<usize> {
        (0..self.count).find(|&index| self.button(index).contains(x, y))
    }

    pub fn paint<'a>(self, brush: &mut Brush, buttons: impl IntoIterator<Item = (&'a str, State)>) {
        for (index, (label, state)) in buttons.into_iter().take(self.count).enumerate() {
            Button::new(self.button(index), label).paint(brush, state);
        }
    }

    /// Paint compact dialog buttons with their individual action roles.
    pub fn paint_actions<'a>(
        self,
        brush: &mut Brush,
        buttons: impl IntoIterator<Item = (&'a str, Kind, State)>,
    ) {
        self.paint_feedback(
            brush,
            buttons
                .into_iter()
                .map(|(label, kind, state)| (label, kind, state, 0.0)),
        );
    }

    /// Paint actions with their current pointer tint strengths.
    pub fn paint_feedback<'a>(
        self,
        brush: &mut Brush,
        buttons: impl IntoIterator<Item = (&'a str, Kind, State, f32)>,
    ) {
        let rings = buttons
            .into_iter()
            .map(|(label, kind, state, tint)| (label, kind, state, tint, None));

        self.paint_eased(brush, rings);
    }

    /// Paint actions with pointer tints and optional eased focus ring amounts.
    pub fn paint_eased<'a>(
        self,
        brush: &mut Brush,
        buttons: impl IntoIterator<Item = (&'a str, Kind, State, f32, Option<f32>)>,
    ) {
        let buttons = buttons.into_iter().take(self.count);

        for (index, (label, kind, state, tint, ring)) in buttons.enumerate() {
            let mut button = Button::new(self.button(index), label)
                .kind(kind)
                .radius(8)
                .focus_gap(0);

            if let Some(ring) = ring {
                button = button.focus_amount(ring);
            }

            if tint > 0.0 {
                button.pointer_tint(tint).paint(brush, state);
            } else {
                button.paint(brush, state);
            }
        }
    }
}

/// A name field paired with a read-only suffix.
///
/// ```text
/// use stilra_ui::{Rect, widgets::SuffixField};
/// let field = SuffixField::new(Rect::new(0, 0, 300, 30));
/// assert_eq!(field.input().width, 236);
/// ```
pub struct SuffixField {
    row: Rect,
}

impl SuffixField {
    pub fn new(row: Rect) -> Self {
        Self { row }
    }

    pub fn input(&self) -> Rect {
        Rect {
            width: (self.row.width - 64).max(0),
            ..self.row
        }
    }

    pub fn paint(&self, brush: &mut Brush, edit: &TextEdit, suffix: &str, focused: bool) {
        let field = self.input();
        let style = Style::new(14, 500);
        TextField::new(field)
            .style(style)
            .paint(brush, edit, focused);
        let suffix_area = Rect::new(field.right() + 6, field.y, 56, field.height);
        brush.label_left(suffix, style, suffix_area, brush.theme.text2);
    }
}

/// A selectable option with a title and detail line.
///
/// ```
/// # use stilra_ui::{Brush, Rect, widgets::option_row};
/// # fn draw(brush: &mut Brush, row: Rect) {
/// option_row(brush, row, ["Removable drive", "8 GB"], false, true);
/// # }
/// ```
pub fn option_row(
    brush: &mut Brush,
    row: Rect,
    [title, detail]: [&str; 2],
    selected: bool,
    enabled: bool,
) {
    option_row_feedback(brush, row, [title, detail], selected, enabled, 0.0);
}

pub fn option_row_feedback(
    brush: &mut Brush,
    row: Rect,
    [title, detail]: [&str; 2],
    selected: bool,
    enabled: bool,
    tint: f32,
) {
    let fill = if selected {
        brush.theme.soft
    } else {
        brush.theme.card
    };

    let ink = if enabled {
        brush.theme.text1
    } else {
        brush.theme.text3
    };
    brush.painter.fill(row, 8, fill);

    if enabled {
        brush.tint(row, 8, brush.theme.text1, tint);
    }

    if selected {
        brush.painter.ring(row, 8, 1, brush.theme.accent);
    }

    let inner = row.inset(8);
    brush.label_left(
        title,
        Style::new(13, 500),
        Rect {
            height: 14,
            ..inner
        },
        ink,
    );
    brush.label_left(
        detail,
        Style::new(12, 450),
        Rect {
            y: inner.y + 15,
            height: 14,
            ..inner
        },
        ink,
    );
}

/// A labeled task, integral progress bar and action row.
///
/// ```
/// # use stilra_ui::{Brush, Rect, widgets::OperationProgress};
/// # fn draw(brush: &mut Brush, row: Rect, footer: Rect) {
/// OperationProgress::new("Copying", 2, 5).paint(brush, row, footer, "Cancel");
/// # }
/// ```
pub struct OperationProgress<'a> {
    label: &'a str,
    done: u64,
    total: u64,
}

impl<'a> OperationProgress<'a> {
    pub fn new(label: &'a str, done: u64, total: u64) -> Self {
        Self { label, done, total }
    }

    pub fn paint(self, brush: &mut Brush, row: Rect, footer: Rect, action: &str) {
        self.paint_feedback(brush, row, footer, action, 0.0);
    }

    pub fn paint_feedback(
        self,
        brush: &mut Brush,
        row: Rect,
        footer: Rect,
        action: &str,
        tint: f32,
    ) {
        brush.label_left(self.label, Style::new(13, 450), row, brush.theme.text2);
        let bar = Rect::new(row.x, row.bottom() + 8, row.width, 6);
        brush.painter.fill(bar, 3, brush.theme.track);
        let fill = (bar.width as u64)
            .saturating_mul(self.done.min(self.total))
            .checked_div(self.total);
        if let Some(width) = fill {
            brush.painter.fill(
                Rect {
                    width: width as i32,
                    ..bar
                },
                3,
                brush.theme.accent,
            );
        }

        Button::new(footer, action)
            .pointer_tint(tint)
            .paint(brush, State::default());
    }
}
