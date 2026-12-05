use crate::{Rect, interact::State};

use super::{Brush, Button, Kind};

/// Outcome of activating one of a confirmation dialog's two controls.
///
/// ```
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
/// ```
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
}

impl Default for ConfirmDialog {
    fn default() -> Self {
        Self {
            focus: Decision::Cancel,
            gap: 8,
            accept_enabled: true,
            destructive: false,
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
        let width = (footer.width - self.gap).max(0) / 2;

        let offset = match decision {
            Decision::Cancel => 0,
            Decision::Accept => width + self.gap,
        };

        Rect::new(footer.x + offset, footer.y, width, footer.height)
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
        let state = |choice| State {
            focus: self.focus == choice,
            hover: hover == Some(choice),
            disabled: self.choose(choice).is_none(),
            ..State::default()
        };

        let cancel = Button::new(self.button(Decision::Cancel, footer), labels[0]);
        let accept = Button::new(self.button(Decision::Accept, footer), labels[1]);

        let accept = if self.destructive {
            accept.kind(Kind::Plain).fill(brush.theme.danger)
        } else {
            accept.primary()
        };

        cancel.paint(brush, state(Decision::Cancel));
        accept.paint(brush, state(Decision::Accept));
    }
}
