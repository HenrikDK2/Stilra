//! Where the power menu elements sit, shared by painting and hit testing.

use super::menu::{ITEMS, View};
use stilra_ui::{
    Rect,
    widgets::{ConfirmDialog, Decision},
};

const CARD_WIDTH: i32 = 320;
const PADDING: i32 = 12;
const ROW_HEIGHT: i32 = 48;
const ROW_GAP: i32 = 4;
const CONFIRM_HEIGHT: i32 = 160;
const BUTTON_HEIGHT: i32 = 36;

/// What a pointer position is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Row(usize),
    Confirm(Decision),
    /// The card, between controls.
    Card,
    /// The scrim around the card.
    Outside,
}

/// Geometry for a window of one size.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    window: Rect,
}

impl Layout {
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            window: Rect::new(0, 0, width, height),
        }
    }

    pub fn window(&self) -> Rect {
        self.window
    }

    /// The card, centered in the window.
    pub fn card(&self, view: View) -> Rect {
        let height = match view {
            View::List => 2 * PADDING + ITEMS.len() as i32 * (ROW_HEIGHT + ROW_GAP) - ROW_GAP,
            View::Confirm(_) => CONFIRM_HEIGHT,
        };

        self.window.place(CARD_WIDTH, height, 0.5, 0.5)
    }

    /// List row `index`.
    pub fn row(&self, index: usize) -> Rect {
        let card = self.card(View::List);
        let top = card.y + PADDING + index as i32 * (ROW_HEIGHT + ROW_GAP);

        Rect::new(card.x + PADDING, top, card.width - 2 * PADDING, ROW_HEIGHT)
    }

    pub fn footer(&self, view: View) -> Rect {
        let card = self.card(view);

        Rect::new(
            card.x + PADDING,
            card.bottom() - PADDING - BUTTON_HEIGHT,
            card.width - 2 * PADDING,
            BUTTON_HEIGHT,
        )
    }

    /// Title and warning area of the confirm view.
    pub fn message(&self, view: View) -> Rect {
        let card = self.card(view);

        Rect::new(
            card.x + PADDING,
            card.y + PADDING,
            card.width - 2 * PADDING,
            card.height - 3 * PADDING - BUTTON_HEIGHT,
        )
    }

    pub fn target(&self, view: View, confirm: ConfirmDialog, x: f64, y: f64) -> Target {
        let (x, y) = (x as i32, y as i32);

        let control = match view {
            View::List => (0..ITEMS.len())
                .find(|&index| self.row(index).contains(x, y))
                .map(Target::Row),
            View::Confirm(_) => confirm.hit(x, y, self.footer(view)).map(Target::Confirm),
        };

        control.unwrap_or_else(|| {
            if self.card(view).contains(x, y) {
                Target::Card
            } else {
                Target::Outside
            }
        })
    }
}
