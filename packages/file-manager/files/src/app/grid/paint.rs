use files_core::Kind;
use stilra_app::ui::{
    Brush,
    widgets::{GridItem, GridView},
};

use super::super::{
    layout::Layout,
    list::{List, preview},
};

use super::Grid;
use super::Thumbnails;

impl Grid {
    pub fn paint(
        self,
        brush: &mut Brush,
        layout: Layout,
        list: &List,
        thumbs: &Thumbnails,
        now: Option<u64>,
    ) {
        let entries = &list.entries;
        GridView::new(layout.list, entries.visible().len(), self.size())
            .position(list.scroll, list.hovered)
            .icon_size(self.icon_size())
            .paint(brush, |index| {
                let id = entries.visible()[index];
                let kind = entries.kind(id).unwrap_or(Kind::Other);
                let name = entries.name(id);
                let mut item = GridItem::new(preview(kind, name, thumbs.tiles.get(id)));

                if let Some(name) = name {
                    item = item.label(name.to_string_lossy());
                }

                (list.selection(index, id, entries.selected(id), now), item)
            });
    }
}
