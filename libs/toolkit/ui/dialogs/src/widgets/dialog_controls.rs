use super::{Brush, Button, Modal};
use crate::{IconKind, Rect, interact::State};

/// A dialog heading with an icon, title and up to two subtitle lines.
/// ```
/// # use stilra_ui_dialogs::{Brush, IconKind, Rect, widgets::DialogHeading};
/// # fn draw(brush: &mut Brush, row: Rect) {
/// DialogHeading::new(IconKind::Lock, "Authenticate", "Install updates").paint(brush, row);
/// # }
/// ```
pub struct DialogHeading<'a> {
    icon: IconKind,
    title: &'a str,
    subtitle: &'a str,
    titles: Vec<String>,
    lines: Vec<String>,
    error: bool,
}

impl<'a> DialogHeading<'a> {
    const GAP: i32 = 2;
    pub const MAX_HEIGHT: i32 = 2 * Modal::TITLE_LINE + Self::GAP + 2 * Modal::DETAIL_LINE;

    pub fn new(icon: IconKind, title: &'a str, subtitle: &'a str) -> Self {
        Self {
            icon,
            title,
            subtitle,
            titles: Vec::new(),
            lines: Vec::new(),
            error: false,
        }
    }

    /// Draw an error in the subtitle slot without moving the title or content.
    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    pub fn wrap(self, brush: &mut Brush, width: i32) -> Self {
        self.measured(brush.text, width, 2)
    }

    /// Wrap before drawing so layout, pointer targets and painting agree.
    pub fn measured(mut self, text: &mut crate::Text, width: i32, lines: usize) -> Self {
        let width = Modal::wrap_width(width - 48);
        self.titles = text.wrap(self.title, Modal::TITLE, width, 2).to_vec();
        self.lines = text.wrap(self.subtitle, Modal::BODY, width, lines).to_vec();
        self
    }

    pub fn height(&self) -> i32 {
        let title = self.titles.len().max(1) as i32 * Modal::TITLE_LINE;
        if self.subtitle.is_empty() {
            title.max(44)
        } else {
            title + Self::GAP + self.lines.len().max(1) as i32 * Modal::DETAIL_LINE
        }
    }

    pub fn paint(&self, brush: &mut Brush, row: Rect) {
        let theme = brush.theme;
        let icon = row.place(36, 36, 0., 0.5);
        brush.painter.fill(icon, 8, theme.card);
        brush.painter.glyph(0, self.icon, icon, 22, theme.accent);
        let mut line = Rect::new(
            icon.right() + 12,
            row.y,
            (row.width - 48).max(0),
            Modal::TITLE_LINE,
        );
        if self.subtitle.is_empty() {
            line.y += (row.height - self.titles.len().max(1) as i32 * line.height) / 2;
        }
        for title in Self::lines(&self.titles, self.title) {
            brush.label_left(title, Modal::TITLE, line, theme.text1);
            line.y += line.height;
        }

        line.y += Self::GAP;
        line.height = Modal::DETAIL_LINE;
        for subtitle in Self::lines(&self.lines, self.subtitle) {
            brush.label_left(subtitle, Modal::BODY, line, self.subtitle_ink(theme));
            line.y += line.height;
        }
    }

    fn subtitle_ink(&self, theme: &crate::Theme) -> crate::Rgba {
        if !self.error {
            theme.text2
        } else if theme.prefers_dark() {
            theme.danger
        } else {
            theme.error_text()
        }
    }

    fn lines<'b>(wrapped: &'b [String], original: &'b str) -> impl Iterator<Item = &'b str> {
        wrapped
            .iter()
            .map(String::as_str)
            .chain((wrapped.is_empty() && !original.is_empty()).then_some(original))
    }
}

/// Dialog footer with Cancel and a primary action, sized by the shared Modal rule
/// (Cancel at least 88 px, the primary at least 124 px, 8 px apart, trailing).
/// [`ConfirmDialog`](super::ConfirmDialog) drives it for two-button confirmations.
/// ```
/// # use stilra_ui_dialogs::{Brush, Rect, widgets::DialogActions};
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

#[test]
fn narrow_credential_heading_grows_for_a_wrapped_title() {
    use crate::{Scale, Shapes, Text, Theme, Widgets};

    let mut text = Text::hermetic();
    let area = Rect::new(0, 0, 400, 100);
    let mut pixels = vec![0; (area.width * area.height) as usize];
    Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
        &mut pixels,
        area,
        Scale::ONE,
        |brush| {
            let heading = || {
                DialogHeading::new(
                    IconKind::Lock,
                    "Administrator authentication",
                    "Install updates",
                )
            };
            let wide = heading().wrap(brush, 384);
            let narrow = heading().wrap(brush, 240);
            assert_eq!(narrow.height(), wide.height() + Modal::TITLE_LINE);
            assert!(narrow.height() <= DialogHeading::MAX_HEIGHT);
        },
    );
}

#[test]
fn heading_error_uses_contrasting_ink_only_on_light_surfaces() {
    use crate::{Rgba, Theme};
    let dark = Theme::default();
    let mut light = dark.clone();
    light.popover = Rgba::from_u32(0xf0eeeaff);
    light.text1 = Rgba::from_u32(0x14161cff);
    let heading = DialogHeading::new(IconKind::Ethernet, "Connect", "Check the address");
    assert!(heading.subtitle_ink(&light) == light.text2);
    let error = heading.error(true);
    assert!(error.subtitle_ink(&dark) == dark.danger);
    assert!(error.subtitle_ink(&light) == light.error_text());
}
