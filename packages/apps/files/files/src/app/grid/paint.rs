use files_core::Kind;
use stilra_app::ui::{Brush, Rect, text::Style};

use super::super::{layout::Layout, list::List};
use super::Thumbnails;
use super::{Grid, PADDING};

impl Grid {
    pub fn paint(self, brush: &mut Brush, layout: Layout, list: &List, thumbs: &Thumbnails) {
        let viewport = layout.list;
        let original = brush.painter.clip();
        let clip = original.intersection(viewport.area());

        if clip.is_empty() {
            return;
        }

        let entries = &list.entries;
        let (width, height) = self.size();

        for index in viewport.visible(entries.visible().len(), list.scroll) {
            let cell = viewport.cell(index, list.scroll);
            let clipped = clip.intersection(cell);

            if clipped.is_empty() {
                continue;
            }

            brush.painter.set_clip(clipped);
            let id = entries.visible()[index];
            let selected = entries.selected(id);
            let tile = Rect::new(
                cell.x + (cell.width - width) / 2,
                cell.y + PADDING,
                width,
                height,
            );

            if selected {
                brush.painter.fill(cell.inset(2), 8, brush.theme.soft);
            } else if list.hovered == Some(index) {
                brush.painter.hover(cell.inset(2), 8, brush.theme);
            }

            brush.painter.fill(tile, 8, brush.theme.card);

            if let Some(image) = thumbs.tiles.get(id) {
                brush.painter.image(tile, 8, image.size, &image.pixels);
            } else {
                let directory = entries.kind(id).is_some_and(Kind::is_directory);
                brush.caption(
                    if directory { "▱" } else { "▤" },
                    Style::new(36, 500),
                    tile,
                    if directory {
                        brush.theme.accent_text
                    } else {
                        brush.theme.text2
                    },
                );
            }

            if selected {
                brush.painter.ring(tile, 8, 2, brush.theme.accent);
                let badge = Rect::new(tile.right() - 24, tile.y + 5, 19, 19);
                brush.painter.fill(badge, 10, brush.theme.accent);
                brush.caption("✓", Style::new(13, 650), badge, brush.theme.ink);
            } else {
                brush.painter.ring(tile, 8, 1, brush.theme.border);
            }

            if let Some(name) = entries.name(id) {
                let label = Rect::new(tile.x, tile.bottom() + 5, tile.width, 36);
                brush.filename(&name.to_string_lossy(), Style::new(13, 500), label);
            }
        }

        brush.painter.set_clip(original);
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
