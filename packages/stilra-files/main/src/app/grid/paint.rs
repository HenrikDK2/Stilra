use stilra_app::ui::{
    Brush, IconKind,
    widgets::{GridItem, GridView},
};

use super::super::viewport::View;
use super::{Grid, Thumbnails};

impl Grid {
    pub fn paint(self, brush: &mut Brush, view: &View<'_>, thumbs: &Thumbnails) {
        let list = view.list;
        let layout = view.layout;
        let now = view.item_animation;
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
                let emblem = view.marks.shared(entries, id);
                let mut item = GridItem::new(list.preview(id, Some(thumbs)))
                    .emblem(emblem.then_some(IconKind::Ethernet));

                if let Some(label) = list.label(id)
                    && view.renaming != Some(index)
                {
                    item = item.label(label).expanded(list.expansion.progress(id, now));
                }

                (list.selection(index, id, entries.selected(id), now), item)
            });

        if let Some(index) = view.cursor
            && index < entries.visible().len()
        {
            let cell = layout.list.cell(index, list.scroll);
            brush.item_focus(cell.inset(1), layout.list.area());
        }
    }
}
