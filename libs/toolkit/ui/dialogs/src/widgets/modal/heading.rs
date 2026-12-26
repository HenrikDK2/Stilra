use super::{Brush, Modal, Rect};
use crate::widgets::DialogHeading;

impl Modal {
    pub(super) const CONTENT_GAP: i32 = 16;

    /// A prompt with an icon heading, optional content and a trailing action row.
    /// Pass the height of the measured [`DialogHeading`], or 44 for one line.
    /// ```
    /// use stilra_ui_dialogs::{Rect, widgets::Modal};
    /// let modal = Modal::headed(Rect::new(0, 0, 800, 600), 480, 44, 32);
    /// assert_eq!(modal.content().y, modal.title().bottom() + 16);
    /// assert_eq!(modal.actions().y, modal.content().bottom() + 24);
    /// ```
    pub fn headed(backdrop: Rect, width: i32, heading_height: i32, content: i32) -> Self {
        let heading = heading_height.max(44);
        let height = 3 * Self::INSET
            + heading
            + Self::ACTIONS
            + if content > 0 {
                Self::CONTENT_GAP + content
            } else {
                0
            };
        let bounds = Self::centered(backdrop, width, height.min(backdrop.height));
        Self::at(bounds, 1).with_heading(heading)
    }

    /// Restore the same geometry inside a pre-sized or surface-local card.
    pub fn with_heading(mut self, height: i32) -> Self {
        self.heading = Some(height.max(44));
        self.content =
            (self.actions().y - Self::INSET - self.title().bottom() - Self::CONTENT_GAP).max(0);
        self
    }

    /// Paint the glass and heading, leaving the body and actions to the caller.
    pub fn paint_heading(self, brush: &mut Brush, heading: &DialogHeading<'_>) {
        self.paint_card(brush);
        heading.paint(brush, self.title());
    }
}
