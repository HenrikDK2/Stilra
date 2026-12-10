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
/// [`ConfirmDialog`](super::ConfirmDialog) drives it for two-button confirmations.
/// ```
/// # use stilra_ui::{Brush, Rect, widgets::DialogActions};
/// # fn draw(brush: &mut Brush, row: Rect) {
/// let buttons = DialogActions::new("Connect").busy("Connecting…").paint(brush, row);
/// # }
/// ```
pub struct DialogActions<'a> {
    cancel: &'a str,
    submit: &'a str,
    enabled: bool,
    destructive: bool,
    focus: Option<usize>,
    hover: Option<usize>,
    rings: Option<[f32; 2]>,
    tint: [f32; 2],
}

impl<'a> DialogActions<'a> {
    pub fn new(submit: &'a str) -> Self {
        Self {
            cancel: "Cancel",
            submit,
            enabled: true,
            destructive: false,
            focus: None,
            hover: None,
            rings: None,
            tint: [0.0; 2],
        }
    }

    pub fn cancel(mut self, label: &'a str) -> Self {
        self.cancel = label;
        self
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

    /// Paint the primary action as destructive.
    pub fn destructive(mut self, destructive: bool) -> Self {
        self.destructive = destructive;
        self
    }

    pub fn focus(mut self, focus: Option<usize>) -> Self {
        self.focus = focus;
        self
    }

    /// Hovered button, 0 for Cancel and 1 for the primary.
    pub fn hover(mut self, hover: Option<usize>) -> Self {
        self.hover = hover;
        self
    }

    /// Eased focus ring visibility replacing the snapping ring.
    pub fn focus_rings(mut self, rings: Option<[f32; 2]>) -> Self {
        self.rings = rings;
        self
    }

    pub fn pointer_tint(mut self, tint: [f32; 2]) -> Self {
        self.tint = tint;
        self
    }

    /// Cancel and primary rects at the fixed Modal widths, trailing in `row`,
    /// placed without measuring text. A row without a primary action holds only
    /// Cancel, in the primary's slot, and returns an empty primary rect.
    pub fn buttons(row: Rect, submit: bool) -> [Rect; 2] {
        if submit {
            return trailing_actions(row, Modal::BUTTON_GAP, Modal::BUTTONS);
        }

        let [cancel, _] = Modal::BUTTONS;
        let [_, only] = trailing_actions(row, Modal::BUTTON_GAP, [0, cancel]);

        [only, Rect::new(row.right(), row.y, 0, row.height)]
    }

    pub fn paint(&self, brush: &mut Brush, row: Rect) -> [Rect; 2] {
        let mut width = |label, min| (brush.text.measure(label, super::BUTTON) + 32).max(min);
        let [cancel_min, submit_min] = Modal::BUTTONS;
        let buttons = trailing_actions(
            row,
            Modal::BUTTON_GAP,
            [
                width(self.cancel, cancel_min),
                width(self.submit, submit_min),
            ],
        );

        self.paint_in(brush, buttons)
    }

    /// Paint into `buttons` the caller already placed (hit-testable without text).
    pub fn paint_in(&self, brush: &mut Brush, [cancel, submit]: [Rect; 2]) -> [Rect; 2] {
        let state = |index: usize, disabled| State {
            focus: self.focus == Some(index),
            hover: self.hover == Some(index),
            disabled,
            ..State::default()
        };

        let button = |rect, label, index: usize| {
            let button = Button::new(rect, label)
                .radius(8)
                .focus_gap(0)
                .pointer_tint(self.tint[index]);

            match self.rings {
                Some(rings) => button.focus_amount(rings[index]),
                None => button,
            }
        };

        let primary = button(submit, self.submit, 1);

        let primary = if self.destructive {
            primary.destructive()
        } else {
            primary.primary()
        };

        button(cancel, self.cancel, 0).paint(brush, state(0, false));

        if !submit.is_empty() {
            primary.paint(brush, state(1, !self.enabled));
        }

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
