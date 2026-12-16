//! The open row menu, painted and hit-tested from the same rect.
use super::{Sharing, paint::choice, place::Placed};
use stilra_app::ui::{Brush, Rect, widgets::Menu};

impl Sharing {
    /// An open row menu below its trigger, kept inside the window.
    pub(super) fn popup_area(
        &self,
        text: &mut stilra_app::ui::Text,
        scale: stilra_app::ui::Scale,
        placed: &Placed,
        bounds: Rect,
    ) -> Option<Rect> {
        let popup = self.popup.as_ref()?;
        let items = self.items(&popup.kind);
        let (row, _) = placed.rows.get(popup.line)?;
        let size = Menu::popup_size(text, scale, items.len(), |i| items[i].popup());
        let trigger = choice(*row);
        let at = (
            trigger.right() - size.0 + Menu::POPUP_SHADOW,
            trigger.bottom() + 4 - Menu::POPUP_SHADOW,
        );
        Some(Menu::place_popup(bounds, at, size))
    }

    pub(super) fn paint_popup(&self, brush: &mut Brush, placed: &Placed, bounds: Rect) {
        let Some(popup) = &self.popup else { return };
        let scale = brush.painter.scale();
        let Some(area) = self.popup_area(brush.text, scale, placed, bounds) else {
            return;
        };
        let items = self.items(&popup.kind);
        popup
            .menu
            .paint_popup(brush, area, None, items.len(), |i| items[i].popup());
    }
}
