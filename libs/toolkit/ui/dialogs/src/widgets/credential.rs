use super::{Brush, Modal};
use crate::Rect;

/// The window-filling card every credential prompt (polkit, network secrets,
/// ssh-askpass) shares: the Modal glass and inset, rows measured from the card
/// and the pointer hover tint the interactive rows wear.
///
/// ```
/// # use stilra_ui_dialogs::{Brush, Rect, widgets::{CredentialDialog, Modal}};
/// # fn draw(brush: &mut Brush) {
/// let card = CredentialDialog::new(Rect::new(0, 0, Modal::WIDTH, 240), 240);
/// card.paint(brush);
/// let field = card.row(72, 56);
/// assert_eq!(field.x, Modal::INSET);
/// assert_eq!(field.width, Modal::WIDTH - 2 * Modal::INSET);
/// # }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct CredentialDialog {
    card: Modal,
}

impl CredentialDialog {
    /// A card `height` tall, centered vertically in the window `area`.
    pub fn new(area: Rect, height: i32) -> Self {
        Self {
            card: Modal::within(area, height),
        }
    }

    pub fn paint(self, brush: &mut Brush) {
        self.card.paint_card(brush);
    }

    /// A full-width row `y` px below the card top, inside the Modal inset.
    pub fn row(self, y: i32, height: i32) -> Rect {
        let card = self.card.bounds();

        Rect::new(
            card.x + Modal::INSET,
            card.y + y,
            (card.width - 2 * Modal::INSET).max(0),
            height,
        )
    }

    /// Pointer hover wash over an interactive row at `amount` (0 to 1).
    pub fn hover(brush: &mut Brush, area: Rect, radius: i32, amount: f32) {
        let hover = brush.theme.hover;

        brush.tint(area, radius, hover, amount);
    }
}
