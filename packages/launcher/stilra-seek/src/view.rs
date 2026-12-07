use stilra_app::{
    Size,
    overlay::PointerPaint,
    result_artwork::{Artwork, Source},
    ui::{
        Brush, IconKind, Rect, TextEdit, ViewportGrid,
        interact::PointerHit,
        text::Style,
        widgets::{ItemSelection, ListView, TextField},
    },
};

use crate::{model::Seek, results::Row};

pub const QUERY_HEIGHT: i32 = 66;
pub const ROW_HEIGHT: i32 = 54;
const INSET: i32 = 12;

const MAX_ROWS: usize = 3;
const COPY: usize = 31;

pub struct Layout {
    width: i32,
    height: i32,
}

impl Layout {
    pub fn new(size: Size) -> Self {
        Self {
            width: size.width as i32,
            height: size.height as i32,
        }
    }

    fn query(&self) -> Rect {
        Rect::new(0, 0, self.width, QUERY_HEIGHT.min(self.height))
    }

    pub fn grid(&self, height: i32) -> ViewportGrid {
        ViewportGrid::in_rect(Rect::new(
            INSET,
            self.query().bottom() + 5,
            self.width - INSET * 2,
            (height.min(self.height) - QUERY_HEIGHT - 11).max(0),
        ))
        .row_height(ROW_HEIGHT)
    }
}

pub fn content_height(model: &Seek) -> i32 {
    match model.results.rows.len().min(MAX_ROWS) {
        0 if model.query.value().trim().is_empty() || model.answer.is_some() || model.searching => {
            QUERY_HEIGHT
        }
        0 => QUERY_HEIGHT + 48,
        count => QUERY_HEIGHT + count as i32 * ROW_HEIGHT + 14,
    }
}

pub fn hit(model: &Seek, layout: &Layout, x: f64, y: f64) -> PointerHit<usize> {
    if model.closing() {
        return PointerHit::None;
    }

    let (x, y) = (x as i32, y as i32);
    let entry = entry(layout.query());

    if model.answer.is_some() && copy_area(entry).contains(x, y) {
        return PointerHit::Action(model.pointer_id(COPY));
    }

    let mut field = entry;

    if model.answer.is_some() {
        field.width -= answer_width(field);
    }

    if field.contains(x, y) {
        return PointerHit::Text;
    }

    let grid = layout.grid(model.motion.height(content_height(model)));

    grid.hit(x, y, model.scroll, model.results.rows.len())
        .map_or(PointerHit::None, |index| {
            PointerHit::Action(model.pointer_id(index))
        })
}

pub fn paint(
    model: &Seek,
    brush: &mut Brush,
    layout: &Layout,
    focused: bool,
    pointer: PointerPaint<'_>,
) {
    let rows = &model.results.rows;
    let query = layout.query();
    let y = query.y;
    let height = model
        .motion
        .height(content_height(model))
        .min(layout.height);
    brush.popover(Rect::new(0, y, layout.width, height), 16, true);
    field(
        brush,
        query,
        &model.query,
        model.answer.as_deref(),
        focused && !model.closing(),
        pointer.amount(model.pointer_id(COPY)),
    );

    if height <= QUERY_HEIGHT {
        return;
    }

    let grid = layout.grid(height);
    let list = grid.area();
    let rule = Rect::new(list.x + 8, query.bottom(), list.width - 16, 1);
    brush.painter.line(rule, brush.theme.separator);
    let clip = brush.painter.clip();
    brush.painter.set_clip(clip.intersection(list));

    if rows.is_empty()
        && model.answer.is_none()
        && !model.searching
        && !model.query.value().trim().is_empty()
    {
        brush.label_left(
            "No matches",
            Style::new(14, 400),
            list.inset(12),
            brush.theme.text2,
        );
    }

    ListView::new(grid, rows.len())
        .position(model.scroll, None)
        .item_selection()
        .paint(
            brush,
            |index| {
                let selected = model.selected == index;
                (
                    ItemSelection::appearing(selected, model.motion.selection_progress()),
                    (
                        &rows[index],
                        selected,
                        pointer.amount(model.pointer_id(index)),
                    ),
                )
            },
            |brush, rect, (result, selected, hover)| {
                row(
                    brush,
                    rect,
                    result,
                    result
                        .artwork
                        .as_ref()
                        .and_then(|source| model.art.get(source)),
                    selected,
                    hover,
                );
            },
        );
    brush.painter.set_clip(clip);
}

fn entry(rect: Rect) -> Rect {
    Rect::from_edges(
        rect.x + 58,
        rect.y + 2,
        rect.right() - 20,
        rect.bottom() - 2,
    )
}

fn copy_area(entry: Rect) -> Rect {
    Rect::new(entry.right() - 93, entry.y, 93, entry.height)
}

fn answer_width(entry: Rect) -> i32 {
    (entry.width - 48).clamp(0, 226)
}

fn field(
    brush: &mut Brush,
    rect: Rect,
    query: &TextEdit,
    answer: Option<&str>,
    focused: bool,
    hover: f32,
) {
    let icon = Rect::new(rect.x + 20, rect.y, 26, rect.height);
    brush
        .painter
        .glyph(0, IconKind::Search, icon, 23, brush.theme.text2);
    let entry = entry(rect);
    TextField::new(entry)
        .placeholder("Seek apps and files")
        .style(Style::new(24, 450))
        .rounded(0, 0)
        .unframed()
        .reserve_right(if answer.is_some() {
            answer_width(entry)
        } else {
            0
        })
        .paint(brush, query, focused);

    if let Some(answer) = answer {
        let edge = entry.right() - 103;
        let width = (answer_width(entry) - 90).max(0);
        brush.label_right(
            answer,
            Style::new(24, 500),
            Rect::new(edge - width, entry.y, (width - 16).max(0), entry.height),
            brush.theme.text1,
        );
        brush.painter.line(
            Rect::new(edge, entry.y + 18, 1, entry.height - 36),
            brush.theme.separator,
        );
        let area = copy_area(entry);
        tint(brush, area.inset(6), hover);
        action(brush, area, "Copy");
    }
}

fn row(
    brush: &mut Brush,
    rect: Rect,
    result: &Row,
    artwork: Option<&Artwork>,
    selected: bool,
    hover: f32,
) {
    tint(brush, rect.inset(4), hover);

    if let Some(artwork) = artwork {
        let frame = Rect::new(rect.x + 11, rect.y + 11, 30, 32);
        let (size, pixels) = artwork.pixels();

        let radius = if matches!(artwork, Artwork::Preview(_)) {
            3
        } else {
            0
        };
        brush.painter.image_fit(frame, radius, size, pixels);
    } else {
        let icon = match result.artwork {
            Some(Source::App { .. }) => IconKind::GridLauncher,
            Some(Source::File(_)) => IconKind::File,
            None => IconKind::Folder,
        };

        brush.painter.glyph(
            1,
            icon,
            Rect::new(rect.x + 14, rect.y, 24, rect.height),
            21,
            brush.theme.text2,
        );
    }

    let detail = &result.detail;
    let x = rect.x + 46;
    let width = rect.width - if selected { 156 } else { 64 };

    let (top, height) = if detail.is_empty() {
        (0, ROW_HEIGHT)
    } else {
        (5, 23)
    };
    brush.label_left(
        &result.title,
        Style::new(16, 500),
        Rect::new(x, rect.y + top, width, height),
        brush.theme.text1,
    );

    if !detail.is_empty() {
        brush.label_left(
            detail,
            Style::new(13, 400),
            Rect::new(x, rect.y + 27, width, 20),
            brush.theme.text2,
        );
    }

    if selected {
        let tick = Rect::new(rect.x + 7, rect.y + 17, 3, 20);
        brush.painter.fill(tick, 1, brush.theme.accent);
        action(
            brush,
            Rect::new(rect.right() - 105, rect.y, 87, rect.height),
            "Open",
        );
    }
}

fn tint(brush: &mut Brush, area: Rect, amount: f32) {
    if amount > 0.0 {
        let color = stilra_app::ui::Rgba::TRANSPARENT.lerp(brush.theme.hover, amount);
        brush.painter.fill(area, 8, color);
    }
}

fn action(brush: &mut Brush, area: Rect, verb: &str) {
    brush.label_left(
        "↵",
        Style::new(16, 500),
        Rect::new(area.x + 9, area.y, 22, area.height),
        brush.theme.text1,
    );
    brush.label_left(
        verb,
        Style::new(13, 500),
        Rect::new(area.x + 34, area.y, area.width - 34, area.height),
        brush.theme.text2,
    );
}
