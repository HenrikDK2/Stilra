use files_core::Kind;
use stilra_app::ui::{
    Brush, IconKind,
    widgets::{GridItem, GridView, ListView},
};

use super::super::{
    layout::Layout,
    list::{List, preview},
};

use super::Grid;
use super::Thumbnails;

impl Grid {
    pub fn paint(self, brush: &mut Brush, layout: Layout, list: &List, thumbs: &Thumbnails) {
        let entries = &list.entries;
        let view = ListView::new(layout.list, entries.visible().len())
            .position(list.scroll, list.hovered)
            .cursor(list.cursor);
        GridView::new(view, self.size())
            .icon_size(self.icon_size())
            .paint(brush, |index| {
                let id = entries.visible()[index];
                let kind = entries.kind(id).unwrap_or(Kind::Other);
                let name = entries.name(id);
                let mut item = GridItem::new(preview(kind, name, thumbs.tiles.get(id)));

                if let Some(name) = name {
                    item = item.label(name.to_string_lossy());
                }

                (entries.selected(id), item)
            });
    }

    pub fn paint_switch(self, brush: &mut Brush, layout: Layout) {
        let views = [
            (7, IconKind::List, !self.active),
            (8, IconKind::GridLauncher, self.active),
        ];

        for (index, icon, active) in views {
            let area = layout.header_button(index);

            let (fill, text) = if active {
                (brush.theme.soft, brush.theme.accent_text)
            } else {
                (brush.theme.card, brush.theme.text2)
            };
            brush.painter.fill(area, 7, fill);
            brush.painter.file_symbol(icon, area, 18, text);
        }
    }
}
