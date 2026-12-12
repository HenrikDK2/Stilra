use files_core::Kind;
use stilra_app::ui::{
    Brush,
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
        (now, renaming, cursor): (Option<u64>, Option<usize>, Option<usize>),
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
                let kind = entries.kind(id).unwrap_or(Kind::Other);
                let name = entries.name(id);
                let mut item = GridItem::new(list.preview(kind, name, thumbs.tiles.get(id)));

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
            let original = brush.painter.clip();
            let clip = original.intersection(layout.list.area());
            let cell = layout.list.cell(index, list.scroll);

            if !clip.is_empty() && cell.intersects(clip) {
                brush.painter.set_clip(clip);
                brush.painter.ring(cell.inset(1), 8, 1, brush.theme.focus);
                brush.painter.set_clip(original);
            }
        }
    }
}
