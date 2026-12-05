use files_core::{Column, Entries, EntryId, Kind, Sort};
use files_ops::thumb::{Tile, TileCache};
use stilra_app::ui::{Brush, Rect, text::Style};
use stilra_time::TimeZone;

use super::layout::Layout;

pub(super) const COLUMNS: [(Column, &str); 4] = [
    (Column::Name, "Name"),
    (Column::Size, "Size"),
    (Column::Modified, "Modified"),
    (Column::Type, "Type"),
];

#[derive(Default)]
pub(super) struct List {
    pub entries: Entries,
    pub scroll: i32,
    pub cursor: Option<usize>,
    pub hovered: Option<usize>,
    pub anchor: Option<usize>,
}

impl List {
    pub fn paint_cut(
        &self,
        brush: &mut Brush,
        layout: Layout,
        names: &std::collections::HashSet<std::ffi::OsString>,
        background: stilra_app::ui::Rgba,
    ) {
        let clip = layout.list.area().intersection(brush.painter.clip());

        for index in layout
            .list
            .visible(self.entries.visible().len(), self.scroll)
        {
            let id = self.entries.visible()[index];

            if self
                .entries
                .name(id)
                .is_some_and(|name| names.contains(name))
            {
                let row = layout.list.cell(index, self.scroll).intersection(clip);
                brush.painter.fill(
                    row,
                    0,
                    stilra_app::ui::Rgba {
                        alpha: 140,
                        ..background
                    },
                );
            }
        }
    }

    pub fn reset(&mut self, entries: Entries) {
        *self = Self {
            entries,
            ..Self::default()
        };
    }

    pub fn hit(&self, layout: Layout, x: i32, y: i32) -> Option<usize> {
        layout
            .list
            .hit(x, y, self.scroll, self.entries.visible().len())
    }

    pub fn choose(&mut self, index: usize, layout: Layout, toggle: bool, range: bool) {
        let Some(&id) = self.entries.visible().get(index) else {
            return;
        };

        if range {
            self.entries
                .select_range(self.anchor.unwrap_or(index), index);
        } else {
            self.entries.select(id, toggle);
            self.anchor = Some(index);
        }

        self.cursor = Some(index);
        self.scroll = layout.list.reveal(index, self.scroll);
    }

    pub fn paint_columns(&self, brush: &mut Brush, layout: Layout, sort: Sort) {
        if !layout.columns.intersects(brush.painter.clip()) {
            return;
        }

        brush.painter.line(
            Rect::new(
                layout.columns.x,
                layout.columns.bottom() - 1,
                layout.columns.width,
                1,
            ),
            brush.theme.separator,
        );

        for ((column, title), area) in COLUMNS.into_iter().zip(layout.fields(layout.columns)) {
            let rect = area.inset(6);
            brush.label_left(title, Style::new(12, 550), rect, brush.theme.text3);

            if sort.column == column {
                let marker = Rect::new(rect.right() - 17, area.y, 17, area.height);
                brush.caption(
                    if sort.descending { "▴" } else { "▾" },
                    Style::new(13, 500),
                    marker,
                    brush.theme.text2,
                );
            }
        }
    }

    pub fn paint_rows(
        &self,
        brush: &mut Brush,
        layout: Layout,
        status: (&str, Option<&str>),
        zone: &TimeZone,
        tiles: &TileCache<EntryId>,
    ) {
        self.paint_at(
            brush,
            layout,
            status,
            (zone, Some(tiles)),
            (self.scroll, self.hovered),
        );
    }

    pub fn paint_at(
        &self,
        brush: &mut Brush,
        layout: Layout,
        status: (&str, Option<&str>),
        (zone, tiles): (&TimeZone, Option<&TileCache<EntryId>>),
        (scroll, hovered): (i32, Option<usize>),
    ) {
        let view = layout.list.area();
        let clip = view.intersection(brush.painter.clip());

        if clip.is_empty() {
            return;
        }

        let (message, query) = status;

        if self.entries.visible().is_empty() {
            let message = if message.is_empty() {
                query.filter(|query| !query.is_empty()).map_or_else(
                    || "Folder is empty".into(),
                    |query| format!("No match for “{query}”"),
                )
            } else {
                message.to_owned()
            };
            brush.caption(&message, Style::new(15, 450), view, brush.theme.text3);
            return;
        }

        let previous = brush.painter.clip();
        brush.painter.set_clip(clip);

        for index in layout.list.visible(self.entries.visible().len(), scroll) {
            let row = layout.list.cell(index, scroll);

            if !row.intersects(clip) {
                continue;
            }

            let id = self.entries.visible()[index];

            if self.entries.selected(id) {
                brush.painter.fill(row.inset(2), 8, brush.theme.soft);

                if self.cursor == Some(index) {
                    brush.painter.ring(row.inset(2), 8, 1, brush.theme.accent);
                }
            } else if hovered == Some(index) {
                brush.painter.hover(row.inset(2), 8, brush.theme);
            }

            self.paint_entry(
                brush,
                layout.fields(row),
                id,
                (zone, tiles.and_then(|tiles| tiles.get(id))),
            );
        }

        brush.painter.set_clip(previous);
    }

    fn paint_entry(
        &self,
        brush: &mut Brush,
        [name_area, size_area, date_area, type_area]: [Rect; 4],
        id: EntryId,
        (zone, thumbnail): (&TimeZone, Option<&Tile>),
    ) {
        let Some(name) = self.entries.name(id) else {
            return;
        };

        let kind = self.entries.kind(id).unwrap_or(Kind::Other);
        let directory = kind.is_directory();
        let icon = Rect::new(name_area.x + 7, name_area.y, 24, name_area.height);
        let label = Rect::from_edges(
            icon.right() + 6,
            name_area.y,
            name_area.right() - 6,
            name_area.bottom(),
        );

        if let Some(tile) = thumbnail {
            let area = Rect::new(icon.x + 1, icon.y + (icon.height - 22) / 2, 22, 22);
            brush.painter.image(area, 4, tile.size, &tile.pixels);
        } else {
            brush.caption(
                if directory { "▱" } else { "▤" },
                Style::new(20, 500),
                icon,
                if directory {
                    brush.theme.accent_text
                } else {
                    brush.theme.text2
                },
            );
        }

        brush.label_left(
            &name.to_string_lossy(),
            Style::new(13, 450),
            label,
            brush.theme.text1,
        );

        if let Some(size) = self.entries.size(id).filter(|_| !directory) {
            brush.label_left(
                &bytes(size),
                Style::mono(12),
                size_area.inset(6),
                brush.theme.text2,
            );
        }

        if let Some(time) = self.entries.modified(id) {
            let time = zone.local_time(time);
            let date = time.date;
            let label = format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                date.year, date.month, date.day, time.hour, time.minute
            );
            brush.label_left(
                &label,
                Style::mono(12),
                date_area.inset(6),
                brush.theme.text2,
            );
        }

        let label = match kind {
            Kind::Directory => "Folder",
            Kind::File => "File",
            Kind::Link => "Link",
            Kind::Other => "Other",
        };

        brush.label_left(
            label,
            Style::new(12, 450),
            type_area.inset(6),
            brush.theme.text2,
        );
    }
}

pub(super) fn bytes(count: u64) -> String {
    if count < 1000 {
        return format!("{count} B");
    }

    let mut value = count as f64;

    for symbol in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        value /= 1000.0;

        if value < 1000.0 {
            return format!("{value:.1} {symbol}");
        }
    }

    format!("{count} B")
}
