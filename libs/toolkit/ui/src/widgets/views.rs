use crate::{Rect, ViewportGrid, text::Style};

use super::{Brush, film_preview::paint_film};

mod caption;
mod columns;
mod item;
mod selection;

pub use caption::{COLLAPSED_LINES, INSET as CAPTION_INSET, LINE as CAPTION_LINE};
pub use caption::{STYLE as CAPTION_STYLE, overhang as caption_overhang, wrap_lines};
pub(crate) use caption::{fade as caption_fade, paint_line as paint_caption_line};

pub use columns::{
    ColumnDrag, ColumnHeading, ColumnLayout, ListColumns, column_dividers, column_headers,
};

pub use item::GridItem;
pub use selection::{ItemClick, ItemSelection};

/// Paints visible rows of a borrowed item model using the caller's row delegate.
///
/// ```
/// use stilra_ui::{Rect, ViewportGrid, widgets::ListView};
/// let view = ListView::new(ViewportGrid::in_rect(Rect::new(0, 0, 300, 240)), 12);
/// let view = view.position(32, Some(4)).cursor(Some(5)).ruled();
/// ```
#[derive(Clone, Copy)]
pub struct ListView {
    geometry: ViewportGrid,
    count: usize,
    scroll: i32,
    hover: Option<usize>,
    cursor: Option<usize>,
    ruled: bool,
    item_selection: bool,
}

impl ListView {
    pub fn new(geometry: ViewportGrid, count: usize) -> Self {
        Self {
            geometry,
            count,
            scroll: 0,
            hover: None,
            cursor: None,
            ruled: false,
            item_selection: false,
        }
    }

    pub fn position(mut self, scroll: i32, hover: Option<usize>) -> Self {
        self.scroll = scroll;
        self.hover = hover;

        self
    }

    pub fn cursor(mut self, cursor: Option<usize>) -> Self {
        self.cursor = cursor;
        self
    }

    /// Full-width row bands with a one-logical-pixel separator.
    pub fn ruled(mut self) -> Self {
        self.ruled = true;
        self
    }

    /// Use rounded, inset row selection with the item's current animation.
    pub fn item_selection(mut self) -> Self {
        self.item_selection = true;
        self
    }

    /// Visit each visible cell in model order for a custom row or tile painter.
    pub fn visible_cells(self) -> impl Iterator<Item = (usize, Rect)> {
        self.geometry
            .visible(self.count, self.scroll)
            .map(move |index| (index, self.geometry.cell(index, self.scroll)))
    }

    pub fn paint<T, S: Into<ItemSelection>>(
        self,
        brush: &mut Brush,
        mut item: impl FnMut(usize) -> (S, T),
        mut paint: impl FnMut(&mut Brush, Rect, T),
    ) {
        let previous = brush.painter.clip();
        let clip = previous.intersection(self.geometry.area());

        if clip.is_empty() {
            return;
        }

        brush.painter.set_clip(clip);

        for index in self.geometry.visible_in(self.count, self.scroll, clip) {
            let row = self.geometry.cell(index, self.scroll);

            if !row.intersects(clip) {
                continue;
            }

            let (selection, value) = item(index);
            let selection = selection.into();

            let (area, radius) = if self.item_selection && selection.selected() {
                let width = (row.width - 8).max(0);
                let height = (row.height - 4).max(0);
                let area = Rect::new(row.x + 4, row.y + 2, width, height);
                (area, 8)
            } else if self.ruled {
                (row, 0)
            } else {
                (row.inset(2), 8)
            };

            self.highlight(brush, area, radius, index, selection);

            if self.ruled {
                brush.painter.line(
                    Rect::new(row.x, row.bottom() - 1, row.width, 1),
                    brush.theme.separator,
                );
            }

            paint(brush, row, value);
        }

        brush.painter.set_clip(previous);
    }

    fn highlight(
        self,
        brush: &mut Brush,
        area: Rect,
        radius: i32,
        index: usize,
        selection: ItemSelection,
    ) {
        if selection.selected() {
            selection.paint_row(brush, area, radius);

            if self.cursor == Some(index) {
                brush.painter.ring(area, radius, 1, brush.theme.accent);
            }
        } else if self.hover == Some(index) {
            brush.painter.hover(area, radius, brush.theme);
        }
    }
}

/// A borrowed image or its themed glyph fallback for a list row or grid tile.
///
/// ```
/// use stilra_ui::widgets::ItemPreview;
/// let preview = ItemPreview::Glyph("▤", false);
/// ```
#[derive(Clone, Copy)]
pub enum ItemPreview<'a> {
    Image((usize, usize), &'a [u32]),
    /// A video frame, drawn between film-strip bands (a play badge when small).
    Film((usize, usize), &'a [u32]),
    Glyph(&'a str, bool),
    Icon(crate::IconKind, bool),
    /// Theme artwork by icon name, with a built-in glyph while it loads.
    FileIcon(&'a str, crate::IconKind),
}

impl ItemPreview<'_> {
    /// Paint a fitted image or a file symbol on a rounded card.
    pub fn paint_thumbnail(self, brush: &mut Brush, area: Rect) {
        if let Self::Image((width, height), _) | Self::Film((width, height), _) = self {
            if width == 0 || height == 0 {
                return;
            }

            let ratio =
                (f64::from(area.width) / width as f64).min(f64::from(area.height) / height as f64);
            let fitted = area.place(
                (width as f64 * ratio) as i32,
                (height as f64 * ratio) as i32,
                0.5,
                0.5,
            );
            self.paint(brush, fitted, 10, 35);
        } else {
            brush.painter.fill(area, 12, brush.theme.card);
            self.paint(brush, area, 10, 35);
        }
    }

    pub(super) fn paint(self, brush: &mut Brush, area: Rect, radius: i32, size: i32) {
        match self {
            Self::Image(size, pixels) => brush.painter.image(area, radius, size, pixels),
            Self::Film(size, pixels) => paint_film(brush, area, radius, size, pixels),
            Self::Glyph(glyph, accent) => {
                let ink = if accent {
                    brush.theme.accent_text
                } else {
                    brush.theme.text2
                };
                brush.caption(glyph, Style::new(size, 500), area, ink);
            }
            Self::Icon(kind, accent) => {
                let ink = if accent {
                    brush.theme.accent_text
                } else {
                    brush.theme.text2
                };
                brush.painter.file_symbol(kind, area, size, ink);
            }
            Self::FileIcon(name, fallback) => {
                brush
                    .painter
                    .file_icon(name, fallback, area, size, brush.theme.text2);
            }
        }
    }

    pub fn paint_label(self, brush: &mut Brush, area: Rect, label: &str) {
        self.paint_label_sized(brush, area, label, 20);
    }

    /// Paints a list label with a preview at the given logical pixel size.
    pub fn paint_label_sized(self, brush: &mut Brush, area: Rect, label: &str, size: i32) {
        self.paint_item(brush, area, label, size, ItemSelection::new(false, None, 0));
    }

    /// Paint a list item's artwork and filename, with press scaling on the artwork.
    pub fn paint_item(
        self,
        brush: &mut Brush,
        area: Rect,
        label: &str,
        size: i32,
        selection: ItemSelection,
    ) {
        let icon = Rect::new(area.x + 7, area.y, size + 4, area.height);
        let preview = icon.place(size + 2, size + 2, 0.5, 0.5);
        let preview = selection.scaled_artwork(preview);
        self.paint(brush, preview, 4, selection.scaled(size));
        let label_area =
            Rect::from_edges(icon.right() + 6, area.y, area.right() - 11, area.bottom());
        brush.label_left(label, Style::new(13, 400), label_area, brush.theme.text1);
    }
}

/// Clips and paints visible tiles with selection and hover treatment.
///
/// ```
/// use stilra_ui::{Rect, widgets::GridView};
/// let preview = (96, 80);
/// let cells = GridView::geometry(Rect::new(0, 0, 360, 240), preview);
/// let grid = GridView::new(cells, 9, preview).position(0, Some(3));
/// ```
pub struct GridView {
    view: ListView,
    preview_size: (i32, i32),
    icon_size: i32,
}

impl GridView {
    const ROW_GAP: i32 = 8;
    const COLUMN_GAP: i32 = 16;
    const HORIZONTAL_PADDING: i32 = 4;
    const VERTICAL_PADDING: i32 = 4;
    const CAPTION_GAP: i32 = ItemSelection::ARTWORK_PADDING + 2;
    const CAPTION: i32 = 34;

    /// Center as many full tiles as fit, leaving room below each preview for its caption.
    pub fn geometry(area: Rect, preview: (i32, i32)) -> ViewportGrid {
        let tile = preview.0 + 2 * Self::HORIZONTAL_PADDING;
        let pitch = tile + Self::COLUMN_GAP;
        let columns = ((area.width + Self::COLUMN_GAP) / pitch).max(1);
        let width = area.width.min(columns * pitch - Self::COLUMN_GAP);
        let centered = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + Self::VERTICAL_PADDING,
            width,
            (area.height - Self::VERTICAL_PADDING).max(0),
        );

        ViewportGrid::in_rect(centered)
            .columns(columns)
            .row_height(preview.1 + Self::VERTICAL_PADDING + Self::CAPTION_GAP + Self::CAPTION)
            .gap(Self::ROW_GAP)
            .column_gap(Self::COLUMN_GAP)
    }

    pub fn new(geometry: ViewportGrid, count: usize, preview_size: (i32, i32)) -> Self {
        Self {
            view: ListView::new(geometry, count),
            preview_size,
            icon_size: crate::Theme::GRID_ICON_SIZE,
        }
    }

    pub fn position(mut self, scroll: i32, hover: Option<usize>) -> Self {
        self.view = self.view.position(scroll, hover);

        self
    }

    pub fn icon_size(mut self, size: i32) -> Self {
        self.icon_size = size;
        self
    }

    pub fn label_area(cell: Rect) -> Rect {
        Rect::new(
            cell.x + Self::HORIZONTAL_PADDING,
            cell.bottom() - Self::CAPTION,
            (cell.width - 2 * Self::HORIZONTAL_PADDING).max(0),
            Self::CAPTION,
        )
    }

    pub fn paint<'a>(
        self,
        brush: &mut Brush,
        mut item: impl FnMut(usize) -> (ItemSelection, GridItem<'a>),
    ) {
        let view = self.view;
        let original = brush.painter.clip();
        let clip = original.intersection(view.geometry.area());

        if clip.is_empty() {
            return;
        }

        let (width, height) = self.preview_size;
        let mut expanded = Vec::new();

        for (index, cell) in view.visible_cells() {
            let clipped = clip.intersection(cell);

            if clipped.is_empty() {
                continue;
            }

            brush.painter.set_clip(clipped);
            let (selection, item) = item(index);
            let label = Self::label_area(cell);
            let width = width.min(label.width);
            let preview = Rect::new(label.x, cell.y + Self::VERTICAL_PADDING, width, height);

            let preview = match item.preview {
                ItemPreview::Image(..) | ItemPreview::Film(..) => preview,
                _ => preview.place(self.icon_size, self.icon_size, 0.5, 0.5),
            };

            let artwork = selection.artwork(brush, preview, view.hover == Some(index));
            item.preview
                .paint(brush, artwork, 6, selection.scaled(self.icon_size));

            if let Some(name) = item.label {
                if item.expansion > 0.0 {
                    expanded.push((selection, name.into_owned(), label, item.expansion));
                } else {
                    selection.filename(brush, &name, label);
                }
            }
        }

        brush.painter.set_clip(clip);

        for (selection, name, label, progress) in expanded {
            selection.expanded_caption(brush, &name, label, progress);
        }

        brush.painter.set_clip(original);
    }
}
