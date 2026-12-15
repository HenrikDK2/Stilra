use super::*;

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
    open: (Option<usize>, i32),
}

impl GridView {
    /// The tile whose expanded caption hangs `overhang` logical pixels below it.
    pub fn open(mut self, index: Option<usize>, overhang: i32) -> Self {
        self.open = (index, overhang);
        self
    }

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
            open: (None, 0),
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
                // A renderer paints in bands: the open caption also draws in a band that only
                // touches the part of it hanging below its tile.
                let hanging = Rect::new(cell.x, cell.bottom(), cell.width, self.open.1);

                if self.open.0 == Some(index) && clip.intersects(hanging) {
                    let (selection, item) = item(index);

                    if let Some(name) = item.label.filter(|_| item.expansion > 0.0) {
                        let label = Self::label_area(cell);
                        expanded.push((selection, name.into_owned(), label, item.expansion));
                    }
                }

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
            if let Some(icon) = item.emblem {
                super::item::paint_emblem(brush, artwork, icon);
            }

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
