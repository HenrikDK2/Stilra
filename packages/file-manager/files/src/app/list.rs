use std::{ffi::OsStr, path::Path};

use files_core::{Column, Entries, EntryId, Kind, Sort};
use files_ops::thumb::{Tile, TileCache};
use stilra_app::ui::{
    Brush, IconKind, Rect, Rgba,
    text::Style,
    widgets::{
        ColumnHeading, ItemClick, ItemPreview, ItemSelection, ListView, column_dividers,
        column_headers,
    },
};

use super::layout::Layout;

mod details;

pub(super) use details::{
    DEFAULT_DETAILS_WIDTHS, Dates, DetailsState, MIN_DETAILS_WIDTHS, details_widths, parse_widths,
};

use details::{DETAILS_TEXT, KIND_NAMES};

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
    pub scroll: i32,
    pub cursor: Option<usize>,
    pub hovered: Option<usize>,
    pub anchor: Option<usize>,
    pub click: Option<(usize, EntryId, ItemClick)>,
    /// Folder sizes that just arrived and the monotonic time they started fading in.
    pub size_fades: Vec<(EntryId, u64)>,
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
        let started = self.size_fades.iter().find(|fade| fade.0 == id);
        let Some((&(_, start), now)) = started.zip(now) else {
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
            .retain(|&(_, start)| now.saturating_sub(start) < SIZE_FADE_NS);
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
                    Column::Size => heading.right_aligned(),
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
        (tiles, now): (&TileCache<EntryId>, Option<u64>),
    ) {
        self.paint_at(
            brush,
            layout,
            status,
            (dates, Some(tiles), now),
            (self.scroll, self.hovered),
        );
    }

    pub fn paint_at(
        &self,
        brush: &mut Brush,
        layout: Layout,
        status: (&str, Option<&str>),
        (dates, tiles, now): (Dates<'_>, Option<&TileCache<EntryId>>, Option<u64>),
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

        ListView::new(layout.list, self.entries.visible().len())
            .position(scroll, hovered)
            .ruled()
            .item_selection()
            .paint(
                brush,
                |index| {
                    let id = self.entries.visible()[index];
                    let selection = self.selection(index, id, self.entries.selected(id), now);
                    (selection, (id, selection))
                },
                |brush, row, (id, selection)| {
                    self.paint_entry(
                        brush,
                        layout,
                        row,
                        (id, selection),
                        (dates, tiles.and_then(|tiles| tiles.get(id)), now),
                    );
                },
            );
    }

    fn paint_entry(
        &self,
        brush: &mut Brush,
        layout: Layout,
        row: Rect,
        (id, selection): (EntryId, ItemSelection),
        (dates, thumbnail, now): (Dates<'_>, Option<&Tile>, Option<u64>),
    ) {
        let Some(name) = self.entries.name(id) else {
            return;
        };

        let [name_area, size_area, date_area, type_area] = layout.fields(row);
        let kind = self.entries.kind(id).unwrap_or(Kind::Other);
        preview(kind, Some(name), thumbnail).paint_item(
            brush,
            name_area,
            &name.to_string_lossy(),
            layout.list_icon_size,
            selection,
        );

        if let Some(size) = self.entries.size(id) {
            let color = self.size_color(id, now, brush.theme.text2);
            brush.label_right(&bytes(size), DETAILS_TEXT, size_area, color);
        }

        if let Some(time) = self.entries.modified(id) {
            brush.label_left(
                &dates.zone.local_time(time).compact(dates.today),
                DETAILS_TEXT,
                date_area,
                brush.theme.text2,
            );
        }

        let label = KIND_NAMES[match kind {
            Kind::Directory => 0,
            Kind::File => 1,
            Kind::Link => 2,
            Kind::Other => 3,
        }];

        brush.label_left(label, DETAILS_TEXT, type_area, brush.theme.text2);
    }
}

pub(super) fn preview<'a>(
    kind: Kind,
    name: Option<&OsStr>,
    tile: Option<&'a Tile>,
) -> ItemPreview<'a> {
    match tile {
        Some(tile) => ItemPreview::Image(tile.size, &tile.pixels),
        None if kind.is_directory() => ItemPreview::Icon(folder_icon(name), true),
        None if kind == Kind::File
            && name.is_some_and(|name| stilra_desktop::is_app_image(Path::new(name))) =>
        {
            ItemPreview::Icon(IconKind::Executable, false)
        }

        None => ItemPreview::Icon(IconKind::File, false),
    }
}

fn folder_icon(name: Option<&OsStr>) -> IconKind {
    match name.and_then(OsStr::to_str) {
        Some("Desktop") => IconKind::Monitor,
        Some("Downloads") => IconKind::Download,
        Some("Music") => IconKind::Headphones,
        Some("Pictures") => IconKind::Picture,
        Some("Videos") => IconKind::Play,
        _ => IconKind::Folder,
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
