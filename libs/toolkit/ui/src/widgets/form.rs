use crate::{Rect, TextEdit, interact::State, text::Style};

use super::{Brush, Button, TextField};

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
