use std::borrow::Cow;

use crate::{Rect, ViewportGrid, text::Style};

use super::Brush;

/// Paints visible rows of a borrowed item model using the caller's row delegate.
///
/// ```
/// use stilra_ui::{Rect, ViewportGrid, widgets::ListView};
/// let view = ListView::new(ViewportGrid::in_rect(Rect::new(0, 0, 300, 240)), 12);
/// let view = view.position(32, Some(4)).cursor(Some(5));
/// ```
#[derive(Clone, Copy)]
pub struct ListView {
    geometry: ViewportGrid,
    count: usize,
    scroll: i32,
    hover: Option<usize>,
    cursor: Option<usize>,
}

impl ListView {
    pub fn new(geometry: ViewportGrid, count: usize) -> Self {
        Self {
            geometry,
            count,
            scroll: 0,
            hover: None,
            cursor: None,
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

    /// Visit each visible cell in model order for a custom row or tile painter.
    pub fn visible_cells(self) -> impl Iterator<Item = (usize, Rect)> {
        self.geometry
            .visible(self.count, self.scroll)
            .map(move |index| (index, self.geometry.cell(index, self.scroll)))
    }

    pub fn paint<T>(
        self,
        brush: &mut Brush,
        mut item: impl FnMut(usize) -> (bool, T),
        mut paint: impl FnMut(&mut Brush, Rect, T),
    ) {
        let previous = brush.painter.clip();
        let clip = previous.intersection(self.geometry.area());

        if clip.is_empty() {
            return;
        }

        brush.painter.set_clip(clip);

        for (index, row) in self.visible_cells() {
            if !row.intersects(clip) {
                continue;
            }

            let (selected, value) = item(index);
            self.highlight(brush, row, index, selected);
            paint(brush, row, value);
        }

        brush.painter.set_clip(previous);
    }

    fn highlight(self, brush: &mut Brush, cell: Rect, index: usize, selected: bool) {
        let area = cell.inset(2);

        if selected {
            brush.painter.fill(area, 8, brush.theme.soft);

            if self.cursor == Some(index) {
                brush.painter.ring(area, 8, 1, brush.theme.accent);
            }
        } else if self.hover == Some(index) {
            brush.painter.hover(area, 8, brush.theme);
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
    Glyph(&'a str, bool),
    Icon(crate::IconKind, bool),
}

impl ItemPreview<'_> {
    fn paint(self, brush: &mut Brush, area: Rect, radius: i32, size: i32) {
        match self {
            Self::Image(size, pixels) => brush.painter.image(area, radius, size, pixels),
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
        }
    }

    pub fn paint_label(self, brush: &mut Brush, area: Rect, label: &str) {
        let icon = Rect::new(area.x + 7, area.y, 24, area.height);

        let preview = match self {
            Self::Image(..) => Rect::new(icon.x + 1, icon.y + (icon.height - 22) / 2, 22, 22),
            Self::Glyph(..) | Self::Icon(..) => icon,
        };

        self.paint(brush, preview, 4, 20);
        let label_area =
            Rect::from_edges(icon.right() + 6, area.y, area.right() - 6, area.bottom());
        brush.label_left(label, Style::new(13, 450), label_area, brush.theme.text1);
    }
}

/// A tile's preview and optional caption, borrowed or owned by the model.
///
/// ```
/// use stilra_ui::widgets::{GridItem, ItemPreview};
/// let item = GridItem::new(ItemPreview::Glyph("▤", false)).label("Example".into());
/// ```
pub struct GridItem<'a> {
    preview: ItemPreview<'a>,
    label: Option<Cow<'a, str>>,
}

impl<'a> GridItem<'a> {
    pub fn new(preview: ItemPreview<'a>) -> Self {
        Self {
            preview,
            label: None,
        }
    }

    pub fn label(mut self, label: Cow<'a, str>) -> Self {
        self.label = Some(label);
        self
    }
}

/// Clips and paints visible tiles with selection and hover treatment.
///
/// ```
/// use stilra_ui::{Rect, ViewportGrid, widgets::{GridView, ListView}};
/// let cells = ViewportGrid::in_rect(Rect::new(0, 0, 360, 240)).columns(3).row_height(112);
/// let grid = GridView::new(ListView::new(cells, 9), (96, 64));
/// ```
pub struct GridView {
    view: ListView,
    preview_size: (i32, i32),
    padding: i32,
}

impl GridView {
    /// Center as many full tiles as fit, leaving room below each preview for its caption.
    pub fn geometry(area: Rect, preview: (i32, i32), padding: i32, caption: i32) -> ViewportGrid {
        let tile = (preview.0 + 2 * padding).max(1);
        let columns = (area.width / tile).max(1);
        let width = area.width.min(columns * tile);
        let centered = Rect::new(
            area.x + (area.width - width) / 2,
            area.y,
            width,
            area.height,
        );

        ViewportGrid::in_rect(centered)
            .columns(columns)
            .row_height(preview.1 + caption + 2 * padding)
    }

    pub fn new(view: ListView, preview_size: (i32, i32)) -> Self {
        Self {
            view,
            preview_size,
            padding: 8,
        }
    }

    pub fn padding(mut self, padding: i32) -> Self {
        self.padding = padding;
        self
    }

    pub fn paint<'a>(self, brush: &mut Brush, mut item: impl FnMut(usize) -> (bool, GridItem<'a>)) {
        let view = self.view;
        let original = brush.painter.clip();
        let clip = original.intersection(view.geometry.area());

        if clip.is_empty() {
            return;
        }

        let (width, height) = self.preview_size;

        for (index, cell) in view.visible_cells() {
            let clipped = clip.intersection(cell);

            if clipped.is_empty() {
                continue;
            }

            brush.painter.set_clip(clipped);
            let (selected, item) = item(index);
            let tile = Rect::new(
                cell.x + (cell.width - width) / 2,
                cell.y + self.padding,
                width,
                height,
            );
            view.highlight(brush, cell, index, selected);
            brush.painter.fill(tile, 8, brush.theme.card);
            item.preview.paint(brush, tile, 8, 36);

            if selected {
                brush.painter.ring(tile, 8, 2, brush.theme.accent);
                let badge = Rect::new(tile.right() - 24, tile.y + 5, 19, 19);
                brush.painter.fill(badge, 10, brush.theme.accent);
                brush.caption("✓", Style::new(13, 650), badge, brush.theme.ink);
            } else {
                brush.painter.ring(tile, 8, 1, brush.theme.border);
            }

            if let Some(name) = item.label {
                let label = Rect::new(tile.x, tile.bottom() + 5, tile.width, 36);
                brush.filename(&name, Style::new(13, 500), label);
            }
        }

        brush.painter.set_clip(original);
    }
}

/// Paints a list heading with an optional ascending or descending marker.
///
/// ```
/// # use stilra_ui::{Brush, Rect, widgets::column_headers};
/// # fn draw(brush: &mut Brush, heading: Rect) {
/// column_headers(brush, heading, [(heading, "Name", Some(false))]);
/// # }
/// ```
pub fn column_headers<'a>(
    brush: &mut Brush,
    area: Rect,
    columns: impl IntoIterator<Item = (Rect, &'a str, Option<bool>)>,
) {
    if !area.intersects(brush.painter.clip()) {
        return;
    }

    brush.painter.line(
        Rect::new(area.x, area.bottom() - 1, area.width, 1),
        brush.theme.separator,
    );

    for (column, title, descending) in columns {
        let label = column.inset(6);
        brush.label_left(title, Style::new(12, 550), label, brush.theme.text3);

        if let Some(descending) = descending {
            let marker = Rect::new(label.right() - 17, column.y, 17, column.height);
            brush.caption(
                if descending { "▴" } else { "▾" },
                Style::new(13, 500),
                marker,
                brush.theme.text2,
            );
        }
    }
}
