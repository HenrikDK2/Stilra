use super::View;
use crate::zerotier::input::RowMenu;
use panel_system::zerotier::Snapshot;
use stilra_ui::{Brush, Rect, widgets::Menu};

impl View {
    /// The row menu, over the list and kept inside the popup.
    pub(super) fn paint_menu(&mut self, brush: &mut Brush, visible: Rect, data: &Snapshot) {
        let Some(id) = self.menu.as_ref().map(|menu| menu.id().to_owned()) else {
            return;
        };
        if self.peer(data, &id).is_none() {
            self.menu = None;
            return;
        }
        let Some(menu) = &mut self.menu else {
            return;
        };
        let items = menu.rows();
        let size = Menu::popup_size(brush.text, brush.painter.scale(), RowMenu::COUNT, &items);
        menu.area = Menu::place_popup(visible, menu.at, size);
        menu.view
            .paint_popup(brush, menu.area, None, RowMenu::COUNT, &items);
    }
}
