use crate::{Rect, Text, interact::State, text::Style};

use super::{Brush, Button, DialogCard, dialog_controls::trailing_actions};

const BODY: Style = Style::new(13, 450);
const LINE_HEIGHT: i32 = 18;
const MAX_LINES: usize = 3;
const ROOMY_BODY: Style = Style::new(13, 400);
const ROOMY_LINE: i32 = 20;

/// Outcome of activating one of a confirmation dialog's two controls.
///
/// ```text
/// use stilra_ui::widgets::{ConfirmDialog, Decision};
///
/// let mut dialog = ConfirmDialog::new().initial_focus(Decision::Accept);
/// assert_eq!(dialog.activate(), Some(Decision::Accept));
/// dialog.move_focus();
/// assert_eq!(dialog.activate(), Some(Decision::Cancel));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Decision {
    #[default]
    Cancel,
    Accept,
}

/// Two-button confirmation controls. The app supplies the footer rectangle,
/// paints the surrounding content, and translates input into focus and actions.
///
/// ```text
/// use stilra_ui::{Rect, widgets::{ConfirmDialog, Decision}};
///
/// let dialog = ConfirmDialog::new().gap(8).accept_enabled(false);
/// let footer = Rect::new(0, 0, 208, 36);
/// assert_eq!(dialog.hit(150, 18, footer), Some(Decision::Accept));
/// assert_eq!(dialog.activate(), Some(Decision::Cancel));
/// assert_eq!(dialog.choose(Decision::Accept), None);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct ConfirmDialog {
    focus: Decision,
    gap: i32,
    accept_enabled: bool,
    destructive: bool,
    roomy: bool,
    rings: Option<[f32; 2]>,
}

impl Default for ConfirmDialog {
    fn default() -> Self {
        Self {
            focus: Decision::Cancel,
            gap: 8,
            accept_enabled: true,
            destructive: false,
            roomy: false,
            rings: None,
        }
    }
}

impl ConfirmDialog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn initial_focus(mut self, focus: Decision) -> Self {
        self.focus = focus;
        self
    }

    pub fn gap(mut self, gap: i32) -> Self {
        self.gap = gap.max(0);
        self
    }

    pub fn accept_enabled(mut self, enabled: bool) -> Self {
        self.accept_enabled = enabled;
        self
    }

    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// Use a left-aligned heading and leave 24 px around the message and actions.
    pub fn roomy(mut self) -> Self {
        self.roomy = true;
        self
    }

    /// Eased focus ring visibility of Cancel and the accept button, replacing the snapping ring.
    pub fn focus_rings(mut self, rings: [f32; 2]) -> Self {
        self.rings = Some(rings);
        self
    }

    pub fn focus(self) -> Decision {
        self.focus
    }

    /// Focus a control and return whether the focus changed.
    pub fn focus_on(&mut self, next: Decision) -> bool {
        let changed = self.focus != next;
        self.focus = next;

        changed
    }

    /// Handle a pressed Linux key code. Return a decision on activation or Escape.
    pub fn key(&mut self, code: u32) -> Option<Decision> {
        const ESCAPE: u32 = 1;
        const TAB: u32 = 15;
        const ENTER: u32 = 28;
        const SPACE: u32 = 57;
        const LEFT: u32 = 105;
        const RIGHT: u32 = 106;

        match code {
            ESCAPE => Some(Decision::Cancel),
            ENTER | SPACE => self.activate(),
            TAB | LEFT | RIGHT => {
                self.move_focus();
                None
            }
            _ => None,
        }
    }

    pub fn move_focus(&mut self) {
        self.focus = match self.focus {
            Decision::Cancel => Decision::Accept,
            Decision::Accept => Decision::Cancel,
        };
    }

    fn button(self, decision: Decision, footer: Rect) -> Rect {
        let index = match decision {
            Decision::Cancel => 0,
            Decision::Accept => 1,
        };

        let widths = if self.roomy { [88, 124] } else { [78, 144] };

        trailing_actions(footer, self.gap, widths)[index]
    }

    pub fn footer(self, card: DialogCard) -> Rect {
        if self.roomy {
            let area = card.bounds().inset(24);
            Rect::new(area.x, area.bottom() - 32, area.width, 32)
        } else {
            card.footer()
        }
    }

    /// Size a confirmation card for its heading, wrapped message and actions.
    pub fn card(self, text: &mut Text, backdrop: Rect, title: &str, body: &str) -> DialogCard {
        if self.roomy {
            let card = DialogCard::centered(backdrop, 432, 0);
            let width = (card.bounds().width - 48).clamp(1, 296);
            let lines = text.wrap(body, ROOMY_BODY, width, MAX_LINES);
            let height = 128 + lines.len().max(1) as i32 * ROOMY_LINE;

            return DialogCard::centered(backdrop, card.bounds().width, height);
        }

        let preferred = text
            .measure(title, DialogCard::TITLE)
            .max(text.measure(body, BODY))
            .max(78 + self.gap + 144);
        let card = DialogCard::centered(backdrop, (preferred + 32).min(420), 0);
        let lines = text.wrap(body, BODY, card.row(0, 0).width.max(1), MAX_LINES);
        let height = 94 + lines.len().max(1) as i32 * LINE_HEIGHT;

        DialogCard::centered(backdrop, card.bounds().width, height)
    }

    /// Paint the heading, wrapped message and buttons on a glass card.
    pub fn paint_card(
        self,
        brush: &mut Brush,
        card: DialogCard,
        title: &str,
        body: &str,
        accept: &str,
    ) {
        self.paint_card_feedback(brush, card, (title, body), accept, [0.0; 2]);
    }

    pub fn paint_card_feedback(
        self,
        brush: &mut Brush,
        card: DialogCard,
        (title, body): (&str, &str),
        accept: &str,
        tint: [f32; 2],
    ) {
        let footer = self.footer(card);

        if self.roomy {
            let area = card.bounds().inset(24);
            card.paint_bordered(brush);
            let title_area = Rect::new(area.x, area.y, area.width, 24);
            brush.label_left(title, Style::new(18, 400), title_area, brush.theme.text1);
            let body_area = Rect::new(
                area.x,
                area.y + 28,
                area.width.min(296),
                footer.y - area.y - 44,
            );
            brush.paragraph(body, ROOMY_BODY, body_area, MAX_LINES, brush.theme.text2);
        } else {
            card.paint_content(brush, title, card.row(12, 28));
            let area = card.row(42, footer.y - card.bounds().y - 46);
            brush.paragraph(body, BODY, area, MAX_LINES, brush.theme.text2);
        }

        self.paint_feedback(brush, footer, ["Cancel", accept], tint);
    }

    pub fn hit(self, x: i32, y: i32, footer: Rect) -> Option<Decision> {
        [Decision::Cancel, Decision::Accept]
            .into_iter()
            .find(|&choice| self.button(choice, footer).contains(x, y))
    }

    pub fn activate(self) -> Option<Decision> {
        self.choose(self.focus)
    }

    pub fn choose(self, choice: Decision) -> Option<Decision> {
        (choice == Decision::Cancel || self.accept_enabled).then_some(choice)
    }

    pub fn paint(
        self,
        brush: &mut Brush,
        footer: Rect,
        labels: [&str; 2],
        hover: Option<Decision>,
    ) {
        self.paint_buttons(brush, footer, labels, hover, None);
    }

    pub fn paint_feedback(
        self,
        brush: &mut Brush,
        footer: Rect,
        labels: [&str; 2],
        tint: [f32; 2],
    ) {
        self.paint_buttons(brush, footer, labels, None, Some(tint));
    }

    fn paint_buttons(
        self,
        brush: &mut Brush,
        footer: Rect,
        labels: [&str; 2],
        hover: Option<Decision>,
        tint: Option<[f32; 2]>,
    ) {
        let state = |choice| State {
            focus: self.focus == choice,
            hover: hover == Some(choice),
            disabled: self.choose(choice).is_none(),
            ..State::default()
        };

        let cancel = Button::new(self.button(Decision::Cancel, footer), labels[0])
            .radius(8)
            .focus_gap(0);
        let accept = Button::new(self.button(Decision::Accept, footer), labels[1])
            .radius(8)
            .focus_gap(0);

        let accept = if self.destructive {
            accept.destructive()
        } else {
            accept.primary()
        };

        let (cancel, accept) = match self.rings {
            Some([cancel_ring, accept_ring]) => (
                cancel.focus_amount(cancel_ring),
                accept.focus_amount(accept_ring),
            ),
            None => (cancel, accept),
        };

        let (cancel, accept) = match tint {
            Some([cancel_tint, accept_tint]) => (
                cancel.pointer_tint(cancel_tint),
                accept.pointer_tint(accept_tint),
            ),
            None => (cancel, accept),
        };

        cancel.paint(brush, state(Decision::Cancel));
        accept.paint(brush, state(Decision::Accept));
    }
}
