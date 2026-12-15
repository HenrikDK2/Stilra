use super::{Dialog, Network, auth};
use stilra_app::ui::{Rect, Text, widgets::Modal};

pub(super) const PITCH: i32 = 36;
pub(super) const ROWS: usize = 2;
const LIST_TOP: i32 = 148;
pub(super) struct Geometry {
    pub modal: Modal,
    pub address: Rect,
    pub location: Rect,
    pub refresh: Rect,
    pub back: Rect,
    pub list: Rect,
    pub actions: [Rect; 2],
}

impl Geometry {
    pub fn for_dialog(area: Rect, dialog: &Dialog) -> Self {
        let auth = dialog.authentication.is_some();
        let height = if auth {
            auth::height(dialog).min(area.height - 32)
        } else {
            2 * Modal::INSET + LIST_TOP + ROWS as i32 * PITCH
        };
        let modal = Modal::at(Modal::centered(area, 480, height), 1);
        let title = modal.title();
        let row = |offset, height| Rect::new(title.x, title.y + offset, title.width, height);
        let mut address = row(60, 36);
        address.width -= 104;
        let close = Rect::new(title.right() - 36, title.y + 6, 32, 32);
        let open = Rect::new(address.right() + 8, address.y, 96, address.height);
        let mut location = row(112, 32);
        let refresh = Rect::new(title.right() - 36, location.y, 32, 32);
        let back = Rect::new(title.x + 4, location.y, 32, 32);
        if dialog.listing.parent().is_some() {
            location.x += 40;
            location.width -= 40;
        }
        location.width -= 44;
        Self {
            modal,
            address,
            location,
            refresh,
            back,
            list: row(LIST_TOP, ROWS as i32 * PITCH),
            actions: if auth { modal.buttons() } else { [close, open] },
        }
    }

    pub fn row(&self, top: i32) -> Rect {
        Rect::new(self.list.x, self.list.y + top, self.list.width, PITCH)
    }
    pub fn track(&self) -> Rect {
        Rect::new(self.list.right() + 8, self.list.y, 4, self.list.height)
    }
}

impl Network {
    pub(in crate::app) fn drag_area(&self, text: &mut Text, bounds: Rect) -> Option<(Rect, Rect)> {
        if let Some(sharing) = self.active.sharing() {
            return Some(sharing.drag_area(text, bounds));
        }
        let dialog = self.active.browse()?;
        let geometry = Geometry::for_dialog(bounds, dialog);
        let card = geometry.modal.bounds();
        let mut heading = Modal::drag_heading(card);
        if dialog.authentication.is_none() {
            // Reserve the entire close column, even when the action is disabled.
            heading.width = (geometry.actions[0].x - heading.x).max(0);
        }
        Some((card, heading))
    }
}
