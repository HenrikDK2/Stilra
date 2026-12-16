use stilra_app::ui::{
    Brush, IconKind,
    widgets::{GridItem, GridView},
};

use super::super::{layout::Layout, list::List};

use super::Grid;
use super::Thumbnails;

impl Grid {
    /// `renaming` is the tile whose caption the name editor paints in place of the label.
    pub fn paint(
        self,
        brush: &mut Brush,
        layout: Layout,
        list: &List,
        thumbs: &Thumbnails,
        (now, renaming, cursor, shared): (
            Option<u64>,
            Option<usize>,
            Option<usize>,
            &[std::ffi::OsString],
        ),
    ) {
        let entries = &list.entries;
        GridView::new(layout.list, entries.visible().len(), self.size())
            .position(list.scroll, list.hovered)
            .icon_size(self.icon_size())
            .open(
                list.expansion.revealed.map(|(row, _)| row),
                list.expansion.overhang,
            )
            .paint(brush, |index| {
                let id = entries.visible()[index];
                let name = entries.name(id);
                let emblem = name.is_some_and(|name| shared.iter().any(|s| s == name));
                let mut item = GridItem::new(list.preview(id, Some(thumbs)))
                    .emblem(emblem.then_some(IconKind::Ethernet));

                if let Some(name) = name
                    && renaming != Some(index)
                {
                    item = item
                        .label(name.to_string_lossy())
                        .expanded(list.expansion.progress(id, now));
                }

                (list.selection(index, id, entries.selected(id), now), item)
            });

        if let Some(index) = cursor
            && index < entries.visible().len()
        {
            let cell = layout.list.cell(index, list.scroll);
            brush.item_focus(cell.inset(1), layout.list.area());
        }
    }
}
