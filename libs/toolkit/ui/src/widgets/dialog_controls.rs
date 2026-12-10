use super::{Brush, Button, Modal};
use crate::{IconKind, Rect, interact::State, text::Style};

const SUBTITLE: Style = Style::new(13, 500);

/// A dialog heading with an icon, title and up to two subtitle lines.
/// ```
/// # use stilra_ui::{Brush, IconKind, Rect, widgets::DialogHeading};
/// # fn draw(brush: &mut Brush, row: Rect) {
/// DialogHeading::new(IconKind::Lock, "Authenticate", "Install updates").paint(brush, row);
/// # }
/// ```
pub struct DialogHeading<'a> {
    icon: IconKind,
    title: &'a str,
    subtitle: &'a str,
    lines: Vec<String>,
}

impl<'a> DialogHeading<'a> {
    pub const MAX_HEIGHT: i32 = 26 + 2 * 18;

    pub fn new(icon: IconKind, title: &'a str, subtitle: &'a str) -> Self {
        Self {
            icon,
            title,
            subtitle,
            lines: Vec::new(),
        }
    }

    pub fn wrap(mut self, brush: &mut Brush, width: i32) -> Self {
        self.lines = brush
            .text
            .wrap(self.subtitle, SUBTITLE, (width - 48).max(1), 2)
            .to_vec();
        self
    }

    pub fn height(&self) -> i32 {
        26 + self.lines.len().max(1) as i32 * 18
    }

    pub fn paint(&self, brush: &mut Brush, row: Rect) {
        let theme = brush.theme;
        let icon = Rect::new(row.x, row.y, 36, 36);
        brush.painter.fill(icon, 9, theme.card);
        brush.painter.glyph(0, self.icon, icon, 22, theme.accent);
        let text = Rect::new(row.x + 48, row.y, (row.width - 48).max(0), 24);
        brush.label_left(self.title, Modal::TITLE, text, theme.text1);

        let paint_subtitle = |brush: &mut Brush, index: usize, line: &str| {
            let subtitle = Rect::new(text.x, text.y + 26 + index as i32 * 18, text.width, 18);
            brush.label_left(line, SUBTITLE, subtitle, theme.text2);
        };

        if self.lines.is_empty() {
            paint_subtitle(brush, 0, self.subtitle);
        }

        for (index, line) in self.lines.iter().enumerate() {
            paint_subtitle(brush, index, line);
        }
    }
}

/// Dialog footer with Cancel and a primary action, sized by the shared Modal rule
/// (Cancel at least 88 px, the primary at least 124 px, 8 px apart, trailing).
/// ```
/// # use stilra_ui::{Brush, Rect, widgets::DialogActions};
/// # fn draw(brush: &mut Brush, row: Rect) {
/// let buttons = DialogActions::new("Connect").busy("Connecting…").paint(brush, row);
/// # }
/// ```
pub struct DialogActions<'a> {
    submit: &'a str,
    enabled: bool,
    focus: Option<usize>,
    tint: [f32; 2],
}

impl<'a> DialogActions<'a> {
    pub fn new(submit: &'a str) -> Self {
        Self {
            submit,
            enabled: true,
            focus: None,
            tint: [0.0; 2],
        }
    }

    pub fn busy(self, label: &'a str) -> Self {
        Self {
            submit: label,
            enabled: false,
            ..self
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn focus(mut self, focus: Option<usize>) -> Self {
        self.focus = focus;
        self
    }

    pub fn pointer_tint(mut self, tint: [f32; 2]) -> Self {
        self.tint = tint;
        self
    }

    pub fn paint(&self, brush: &mut Brush, row: Rect) -> [Rect; 2] {
        let mut width = |label, min| (brush.text.measure(label, super::BUTTON) + 32).max(min);
        let [cancel_min, submit_min] = Modal::BUTTONS;
        let [cancel, submit] = trailing_actions(
            row,
            Modal::BUTTON_GAP,
            [width("Cancel", cancel_min), width(self.submit, submit_min)],
        );
        Button::new(cancel, "Cancel")
            .radius(8)
            .focus_gap(0)
            .pointer_tint(self.tint[0])
            .paint(
                brush,
                State {
                    focus: self.focus == Some(0),
                    ..State::default()
                },
            );
        Button::new(submit, self.submit)
            .primary()
            .radius(8)
            .focus_gap(0)
            .pointer_tint(self.tint[1])
            .paint(
                brush,
                State {
                    disabled: !self.enabled,
                    focus: self.focus == Some(1),
                    ..State::default()
                },
            );

        [cancel, submit]
    }
}

pub(super) fn trailing_actions(row: Rect, gap: i32, [cancel, submit]: [i32; 2]) -> [Rect; 2] {
    let gap = gap.min(row.width.max(0));
    let available = (row.width - gap).max(0);
    let overflow = (cancel + submit - available).max(0);
    let cancel = cancel.saturating_sub((overflow + 1) / 2).max(0);
    let submit = submit.min(available - cancel);
    let submit = Rect::new(row.right() - submit, row.y, submit, row.height);
    let cancel = Rect::new(submit.x - gap - cancel, row.y, cancel, row.height);

    [cancel, submit]
}
