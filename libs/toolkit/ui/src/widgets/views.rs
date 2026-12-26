use crate::{Rect, ViewportGrid, text::Style};

use super::{Brush, film_preview::paint_film};

mod caption;
mod columns;
mod grid;
mod item;
mod selection;

pub use columns::{
    ColumnDrag, ColumnHeading, ColumnLayout, ListColumns, column_dividers, column_headers,
};

pub use grid::GridView;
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

    /// Dim cut items after painting their contents, clipped to the damaged viewport.
    pub fn paint_cut(
        self,
        brush: &mut Brush,
        background: crate::Rgba,
        cut: impl Fn(usize) -> bool,
    ) {
        let clip = self.geometry.area().intersection(brush.painter.clip());
        let wash = crate::Rgba {
            alpha: 140,
            ..background
        };

        for index in self.geometry.visible_in(self.count, self.scroll, clip) {
            if cut(index) {
                let area = self.geometry.cell(index, self.scroll).intersection(clip);
                brush.painter.fill(area, 0, wash);
            }
        }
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

            let fitted = crate::image_bounds(area, (width, height));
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
        let label_area = self.paint_item_artwork(brush, area, size, selection);
        brush.label_left(label, Style::new(13, 400), label_area, brush.theme.text1);
    }

    /// Paint only a list item's artwork and return the area its filename would take.
    pub fn paint_item_artwork(
        self,
        brush: &mut Brush,
        area: Rect,
        size: i32,
        selection: ItemSelection,
    ) -> Rect {
        let icon = Rect::new(area.x + ITEM_ICON_INSET, area.y, size + 4, area.height);
        let preview = icon.place(size + 2, size + 2, 0.5, 0.5);
        let preview = selection.scaled_artwork(preview);
        self.paint(brush, preview, 4, selection.scaled(size));

        Rect::from_edges(icon.right() + 6, area.y, area.right() - 11, area.bottom())
    }
}

/// Distance from a list item's left edge to its artwork.
pub const ITEM_ICON_INSET: i32 = 7;

#[test]
fn thin_thumbnails_paint_a_center_line() {
    use crate::{Painter, Shapes, Text, Theme};
    let mut shapes = Shapes::default();
    let mut text = Text::hermetic();
    for size in [(1, 1000), (1000, 1)] {
        let mut pixels = [0; 25];
        let mut painter = Painter::new(&mut pixels, (5, 5), 1, &mut shapes);
        ItemPreview::Image(size, &[u32::MAX; 1000]).paint_thumbnail(
            &mut painter.widgets(&mut text, &Theme::default()),
            Rect::new(0, 0, 5, 5),
        );
        assert_ne!(pixels[12], 0);
        assert_eq!(pixels[0], 0);
    }
}
