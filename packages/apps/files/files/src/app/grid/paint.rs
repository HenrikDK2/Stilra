use files_core::Kind;
use stilra_app::ui::{
    Brush,
    text::Style,
    widgets::{GridItem, GridView, ListView},
};

use super::super::{
    layout::Layout,
    list::{List, preview},
};

use super::Thumbnails;
use super::{Grid, PADDING};

impl Grid {
    pub fn paint(self, brush: &mut Brush, layout: Layout, list: &List, thumbs: &Thumbnails) {
        let entries = &list.entries;
        let view =
            ListView::new(layout.list, entries.visible().len()).position(list.scroll, list.hovered);
        GridView::new(view, self.size())
            .padding(PADDING)
            .paint(brush, |index| {
                let id = entries.visible()[index];
                let kind = entries.kind(id).unwrap_or(Kind::Other);
                let mut item = GridItem::new(preview(kind, thumbs.tiles.get(id)));

                if let Some(name) = entries.name(id) {
                    item = item.label(name.to_string_lossy());
                }

                (entries.selected(id), item)
            });
    }

    pub fn paint_switch(self, brush: &mut Brush, layout: Layout) {
        for (index, label, active) in [(7, "≡", !self.active), (8, "▦", self.active)] {
            let area = layout.header_button(index);

            let (fill, text) = if active {
                (brush.theme.soft, brush.theme.accent_text)
            } else {
                (brush.theme.card, brush.theme.text2)
            };
            brush.painter.fill(area, 7, fill);
            brush.caption(label, Style::new(20, 500), area, text);
        }
    }
}
