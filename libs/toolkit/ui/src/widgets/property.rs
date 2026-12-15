use super::{Brush, Button, Row, SettingsGroup};
use crate::{IconKind, Rect, Rgba, Text, interact::State, text::Style};

const CAPTION: Style = Style::new(12, 400);
const LABEL: Style = Style::new(14, 400);

/// Result of an explicit copy request. The caller expires feedback and owns the clipboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CopyFeedback {
    #[default]
    Idle,
    Copied,
    Failed,
}

impl From<bool> for CopyFeedback {
    fn from(success: bool) -> Self {
        if success { Self::Copied } else { Self::Failed }
    }
}

impl CopyFeedback {
    /// Leave space between the heading and either feedback message.
    pub fn reserve(text: &mut Text) -> i32 {
        text.measure("Copy failed", CAPTION) + 12
    }

    pub fn paint(self, brush: &mut Brush, title: Rect) {
        let (message, ink) = match self {
            Self::Idle => return,
            Self::Copied => ("Copied", brush.theme.text2),
            Self::Failed => ("Copy failed", brush.theme.error_text()),
        };
        brush.label_right(message, CAPTION, title, ink);
    }
}

#[derive(Clone, Copy)]
enum Caption<'a> {
    Plain(&'a str),
    Icon(&'a str, IconKind),
    Settings {
        label: &'a str,
        group: SettingsGroup,
        index: usize,
        button: Option<&'a str>,
    },
    None,
}

/// Copy affordance for a public, read-only value. Supply the original value,
/// including any part hidden by ellipsis. Never pass secrets or editable data.
/// Use the same slot across frames and the returned rectangle for pointer input.
#[derive(Clone, Copy)]
pub struct PropertyRow<'a> {
    rect: Rect,
    caption: Caption<'a>,
    value: &'a str,
    slot: usize,
    style: Style,
    ink: Option<Rgba>,
    positive: bool,
    path: bool,
    feedback: CopyFeedback,
}

impl<'a> PropertyRow<'a> {
    pub fn new(rect: Rect, label: &'a str, value: &'a str, slot: usize) -> Self {
        Self {
            rect,
            caption: Caption::Plain(label),
            value,
            slot,
            style: CAPTION,
            ink: None,
            positive: false,
            path: false,
            feedback: CopyFeedback::Idle,
        }
    }

    /// A caller with an existing label column supplies just the value column.
    pub fn value(rect: Rect, value: &'a str, slot: usize) -> Self {
        Self {
            caption: Caption::None,
            ..Self::new(rect, "", value, slot)
        }
    }

    pub(super) fn settings(
        group: SettingsGroup,
        index: usize,
        label: &'a str,
        value: &'a str,
        slot: usize,
    ) -> Self {
        Self {
            caption: Caption::Settings {
                label,
                group,
                index,
                button: None,
            },
            style: Style::new(13, 400),
            ..Self::new(group.row(index), label, value, slot)
        }
    }

    /// Untruncated payload for a caller-authorized copy action.
    pub fn source(self) -> &'a str {
        self.value
    }

    /// Retain the settings group's existing action beside the copyable value.
    pub fn button(mut self, action: &'a str) -> Self {
        if let Caption::Settings { button, .. } = &mut self.caption {
            *button = Some(action);
        }
        self
    }

    pub fn icon(mut self, icon: IconKind) -> Self {
        if let Caption::Plain(label) = self.caption {
            self.caption = Caption::Icon(label, icon);
        }
        self
    }

    pub fn positive(mut self, positive: bool) -> Self {
        self.positive = positive;
        self
    }

    pub fn feedback(mut self, feedback: CopyFeedback) -> Self {
        self.feedback = feedback;
        self
    }

    pub fn ink(mut self, ink: Rgba) -> Self {
        self.ink = Some(ink);
        self
    }

    pub fn value_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// Ellipsize in the middle so both ends remain visible.
    pub fn path(mut self) -> Self {
        self.path = true;
        self
    }

    /// Reserve room for the copy glyph even while hidden. Keep labels readable
    /// but let long values such as DNS lists use more than half the row.
    pub fn target(self, text: &mut Text) -> Rect {
        let r = self.rect;
        if r.is_empty() || self.value.is_empty() {
            return Rect::default();
        }
        let column = match self.caption {
            Caption::None => r,
            Caption::Settings {
                group,
                index,
                button,
                ..
            } => group.value_area(index, button.is_some()),
            Caption::Plain(_) => r.place(r.width - r.width / 4, r.height, 1., 0.),
            Caption::Icon(..) => r.place(r.width - r.width / 3, r.height, 1., 0.),
        };
        let width = text
            .measure(self.value, self.style)
            .saturating_add(36)
            .min(column.width);
        column.place(width, 28.min(r.height), 1., 0.5)
    }

    fn label(self, brush: &mut Brush, width: i32) {
        let r = self.rect;
        let label = match self.caption {
            Caption::None => return,
            Caption::Settings {
                label,
                group,
                index,
                button,
            } => {
                group.label(brush, index, label);
                if let Some(action) = button {
                    group.paint_button(brush, index, action);
                }
                return;
            }
            Caption::Plain(label) => label,
            Caption::Icon(label, icon) => {
                Row::choice(r, label, self.slot)
                    .style(LABEL)
                    .leading_icon(Some(icon))
                    .highlight_active()
                    .trailing_space(width + 5)
                    .paint(brush, State::default());
                return;
            }
        };
        let area = Rect::new(r.x + 6, r.y, (r.width - width - 14).max(0), r.height);
        brush.label_left(label, LABEL, area, brush.theme.text1);
    }

    fn affordance(self, brush: &mut Brush, target: Rect, state: State) {
        if state.disabled
            || !(state.hover || state.pressed || state.focus || self.feedback != CopyFeedback::Idle)
        {
            return;
        }
        Button::flat_tile(target).paint(brush, state);
        let (icon, ink) = match self.feedback {
            CopyFeedback::Copied => (IconKind::Check, brush.theme.text1),
            CopyFeedback::Failed => (IconKind::Copy, brush.theme.error_text()),
            CopyFeedback::Idle => (IconKind::Copy, brush.theme.text1),
        };
        let glyph = Rect::new(target.x + 4, target.y, 20, target.height);
        brush.painter.glyph(self.slot + 60, icon, glyph, 16, ink);
    }

    pub fn paint(self, brush: &mut Brush, state: State) -> Rect {
        let target = self.target(brush.text);
        if self.rect.is_empty() {
            return Rect::default();
        }
        self.label(brush, target.width);
        if target.is_empty() {
            return target;
        }
        let margin = match self.caption {
            Caption::Icon(..) => 4,
            _ => 6,
        };
        let start = if target.width >= 36 { 22 } else { 0 };
        if start > 0 {
            self.affordance(brush, target, state);
        }
        let value = Rect::new(
            target.x + start,
            self.rect.y,
            (target.width - start - margin).max(0),
            self.rect.height,
        );
        let ink = if self.positive {
            brush.theme.positive()
        } else {
            self.ink.unwrap_or(brush.theme.text2)
        };
        brush.label_right_fitted(self.value, self.style, value, ink, self.path);
        if state.disabled {
            Rect::default()
        } else {
            target
        }
    }
}

#[cfg(test)]
mod tests;
