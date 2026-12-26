use super::grid::Thumbnails;
use files_core::{Column, Entries, EntryId, Kind, Sort};
use stilra_app::ui::{
    Brush, Rect, Rgba,
    text::Style,
    widgets::{ColumnHeading, ItemClick, ItemSelection, ListView, column_dividers, column_headers},
};

use super::layout::Layout;

mod details;
mod expand;
mod preview;
mod scroll;
mod types;

#[cfg(test)]
mod tests;

pub(super) use expand::Expansion;
pub(super) use types::{FileTypes, glyph as category_glyph};

pub(super) use details::{
    DEFAULT_DETAILS_WIDTHS, Dates, DetailsState, MIN_DETAILS_WIDTHS, details_widths, parse_widths,
};

use details::{DETAILS_TEXT, kind_label};

const SIZE_FADE_NS: u64 = 150_000_000;

pub(super) const COLUMNS: [(Column, &str); 4] = [
    (Column::Name, "Name"),
    (Column::Size, "Size"),
    (Column::Modified, "Modified"),
    (Column::Type, "Type"),
];

#[derive(Default)]
pub(super) struct List {
    pub entries: Entries,
    pub search_root: Option<std::path::PathBuf>,
    /// Painted offset. Writing it outside [`List::tick_scroller`] jumps there.
    pub scroll: i32,
    pub scroller: stilra_app::ui::scroll::Scroller,
    /// The last `scroll` the scroller published; a different `scroll` was written from outside.
    scroll_published: i32,
    pub cursor: Option<usize>,
    pub hovered: Option<usize>,
    pub anchor: Option<usize>,
    pub click: Option<(usize, EntryId, ItemClick)>,
    /// Visible sizes that just arrived and the monotonic time they started fading in.
    pub size_fades: std::collections::HashMap<EntryId, u64>,
    pub expansion: Expansion,
    /// Resolved file types, kept across folders.
    pub types: FileTypes,
}

impl List {
    pub fn label(&self, id: EntryId) -> Option<std::borrow::Cow<'_, str>> {
        let name = self.entries.name(id)?.to_string_lossy();
        if let Some(parent) = self
            .search_root
            .as_deref()
            .and_then(|root| self.entries.search_parent(id, root))
        {
            Some(std::borrow::Cow::Owned(format!(
                "{name} · {}",
                parent.display()
            )))
        } else {
            Some(name)
        }
    }

    pub fn paint_cut(
        &self,
        brush: &mut Brush,
        layout: Layout,
        names: &std::collections::HashSet<std::ffi::OsString>,
        background: Rgba,
    ) {
        let entries = self.entries.visible();
        ListView::new(layout.list, entries.len())
            .position(self.scroll, None)
            .paint_cut(brush, background, |index| {
                self.entries
                    .name(entries[index])
                    .is_some_and(|name| names.contains(name))
            });
    }

    pub fn reset(&mut self, entries: Entries) {
        *self = Self {
            entries,
            types: std::mem::take(&mut self.types),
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
            let anchor = *self.anchor.get_or_insert(self.cursor.unwrap_or(index));
            self.entries.select_range(anchor, index);
        } else {
            self.entries.select(id, toggle);
            self.anchor = Some(index);
        }

        self.cursor = Some(index);
        self.reveal(index, layout, stilra_sys::time::monotonic_ns());
    }

    pub fn selection(
        &self,
        index: usize,
        id: EntryId,
        selected: bool,
        now: Option<u64>,
    ) -> ItemSelection {
        let click = self
            .click
            .filter(|&(row, entry, _)| row == index && entry == id);
        ItemSelection::new(
            selected,
            now.and(click).map(|(_, _, animation)| animation),
            now.unwrap_or_default(),
        )
    }

    fn size_color(&self, id: EntryId, now: Option<u64>, color: Rgba) -> Rgba {
        let Some((start, now)) = self.size_fades.get(&id).copied().zip(now) else {
            return color;
        };

        let progress = (now.saturating_sub(start) as f32 / SIZE_FADE_NS as f32).min(1.0);

        Rgba {
            alpha: (f32::from(color.alpha) * progress) as u8,
            ..color
        }
    }

    /// Drops finished fades and reports whether any still need frames.
    pub fn advance_size_fades(&mut self, now: u64) -> bool {
        self.size_fades
            .retain(|_, start| now.saturating_sub(*start) < SIZE_FADE_NS);
        !self.size_fades.is_empty()
    }

    pub fn paint_columns(
        &self,
        brush: &mut Brush,
        layout: Layout,
        (sort, input): (Sort, &super::input::Input),
    ) {
        let active = input.divider_active;
        let columns = COLUMNS.into_iter().zip(layout.fields(layout.columns)).map(
            |((column, title), mut area)| {
                let heading = ColumnHeading::new(title)
                    .sorted((sort.column == column).then_some(sort.descending));
                let heading = match column {
                    Column::Name => {
                        area = Rect::from_edges(area.x + 8, area.y, area.right(), area.bottom());
                        heading
                    }
                    _ => heading,
                };

                (area, heading)
            },
        );
        column_headers(brush, layout.columns, columns);
        column_dividers(
            brush,
            layout.columns,
            layout.details.dividers(layout.columns),
            active,
        );
    }

    pub fn paint_rows(
        &self,
        brush: &mut Brush,
        layout: Layout,
        status: (&str, Option<&str>),
        dates: Dates<'_>,
        (tiles, now, cursor, renaming): (&Thumbnails, Option<u64>, Option<usize>, Option<usize>),
    ) {
        self.paint_at(
            brush,
            layout,
            status,
            (dates, Some(tiles), now),
            (self.scroll, self.hovered, cursor, renaming),
        );
    }

    pub fn paint_at(
        &self,
        brush: &mut Brush,
        layout: Layout,
        status: (&str, Option<&str>),
        (dates, tiles, now): (Dates<'_>, Option<&Thumbnails>, Option<u64>),
        (scroll, hovered, cursor, renaming): (i32, Option<usize>, Option<usize>, Option<usize>),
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

        // One buffer serves the size column of every row.
        let mut text = String::new();
        ListView::new(layout.list, self.entries.visible().len())
            .position(scroll, hovered)
            .ruled()
            .item_selection()
            .paint(
                brush,
                |index| {
                    let id = self.entries.visible()[index];
                    let selection = self.selection(index, id, self.entries.selected(id), now);
                    (selection, (index, id, selection))
                },
                |brush, row, (index, id, selection)| {
                    let context = (dates, tiles, now, &mut text);
                    let editing = renaming == Some(index);
                    self.paint_entry(brush, layout, row, (id, selection, editing), context);

                    if cursor == Some(index) {
                        brush.item_focus(cursor_ring_rect(row), view);
                    }
                },
            );
    }

    fn paint_entry(
        &self,
        brush: &mut Brush,
        layout: Layout,
        row: Rect,
        (id, selection, editing): (EntryId, ItemSelection, bool),
        (dates, thumbnail, now, text): (Dates<'_>, Option<&Thumbnails>, Option<u64>, &mut String),
    ) {
        let Some(name) = self.entries.name(id) else {
            return;
        };

        let [name_area, size_area, date_area, type_area] = layout.fields(row);
        let kind = self.entries.kind(id).unwrap_or(Kind::Other);
        let preview = self.preview(id, thumbnail);

        // The name editor draws the name while it is open, so only the artwork stays.
        if editing {
            preview.paint_item_artwork(brush, name_area, layout.list_icon_size, selection);
        } else {
            preview.paint_item(
                brush,
                name_area,
                &self.label(id).expect("named list row"),
                layout.list_icon_size,
                selection,
            );
        }

        if let Some(size) = self.entries.size(id) {
            let color = self.size_color(id, now, brush.theme.text2);
            text.clear();
            write_bytes(text, size);
            brush.label_left(text, DETAILS_TEXT, size_area, color);
        }

        if let Some(time) = self.entries.modified(id) {
            brush.label_left(
                &dates.zone.local_time(time).compact(dates.today),
                DETAILS_TEXT,
                date_area,
                brush.theme.text2,
            );
        }

        let program = thumbnail.is_some_and(|thumbs| thumbs.program(id));
        let label = kind_label(kind, &name.to_string_lossy(), program);

        brush.label_left(label, DETAILS_TEXT, type_area, brush.theme.text2);
    }
}

pub(super) fn bytes(count: u64) -> String {
    let mut text = String::new();
    write_bytes(&mut text, count);
    text
}

/// Appends the size reading to `out`, so per-row painting can reuse one buffer.
pub(super) fn write_bytes(out: &mut String, count: u64) {
    use std::fmt::Write;
    if count < 1000 {
        _ = write!(out, "{count} B");
        return;
    }

    let mut value = count as f64;

    for symbol in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        value /= 1000.0;

        if value < 1000.0 {
            _ = write!(out, "{value:.1} {symbol}");
            return;
        }
    }

    _ = write!(out, "{count} B");
}

pub(super) fn cursor_ring_rect(row: Rect) -> Rect {
    Rect::new(
        row.x + 4,
        row.y + 2,
        (row.width - 8).max(0),
        (row.height - 4).max(0),
    )
}
