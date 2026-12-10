//! Flash to drive on the shared [`Modal`]: image line, status line, then the
//! drive list, confirmation or progress, and one trailing action row.

use stilra_app::ui::{Rect, widgets::Modal};

use super::Layout;

pub(super) const LINE: i32 = 20;
pub(super) const STATUS: i32 = LINE + 4;
/// Drive rows, the confirmation line and progress start here.
pub(super) const BODY: i32 = STATUS + LINE + 8;
const ROW: i32 = 42;
const ROW_GAP: i32 = 4;
const CONTENT: i32 = BODY + super::ROWS as i32 * (ROW + ROW_GAP) - ROW_GAP;

#[derive(Clone, Copy)]
pub(super) struct Sheet(Modal);

impl Sheet {
    pub fn modal(self) -> Modal {
        self.0
    }

    /// The Cancel/primary pair, trailing.
    pub fn footer(self) -> Rect {
        self.0.actions()
    }

    /// The lone trailing Cancel while a write runs.
    pub fn cancel(self) -> Rect {
        let footer = self.footer();
        let width = Modal::BUTTONS[0];

        Rect::new(footer.right() - width, footer.y, width, footer.height)
    }

    /// A content line `top` px below the heading.
    pub fn line(self, top: i32, height: i32) -> Rect {
        let content = self.0.content();

        Rect::new(content.x, content.y + top, content.width, height)
    }
}

pub(super) fn card(layout: Layout) -> Sheet {
    Sheet(Modal::new(layout.list.area(), Modal::WIDTH, 1, CONTENT))
}

pub(super) fn target_row(card: Sheet, index: usize) -> Rect {
    card.line(BODY + index as i32 * (ROW + ROW_GAP), ROW)
}
