use stilra_app::{
    Size,
    overlay::PointerPaint,
    result_artwork::{Artwork, Source},
    ui::{
        Brush, IconKind, Rect, TextEdit, ViewportGrid,
        interact::{PointerHit, State},
        text::Style,
        widgets::{ItemSelection, KeyHint, Leading, ListView, Row as UiRow, TextField},
    },
};

use crate::{
    model::{COPY, Seek},
    results::Row,
};

pub const QUERY_HEIGHT: i32 = 66;
pub const ROW_HEIGHT: i32 = 54;
const INSET: i32 = 12;

pub const MAX_ROWS: usize = 3;

#[derive(Clone, Copy)]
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
    let entry = TextField::search_entry(layout.query());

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

    if model.results.stale {
        return PointerHit::None;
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
    brush.separator(rule);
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
                        selected.then(|| model.action_hint()),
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
    let entry = TextField::search_entry(rect);
    TextField::search(rect)
        .placeholder("Seek apps and files")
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
        brush.separator(Rect::new(edge, entry.y + 18, 1, entry.height - 36));
        let pill = copy_area(entry).place(
            KeyHint::width(brush, "↵", "Copy"),
            KeyHint::HEIGHT,
            0.5,
            0.5,
        );
        brush.tint(pill, 12, brush.theme.hover, hover);
        KeyHint::new(pill, "↵", "Copy").paint(brush);
    }
}

fn row(
    brush: &mut Brush,
    rect: Rect,
    result: &Row,
    artwork: Option<&Artwork>,
    selected: Option<&str>,
    hover: f32,
) {
    let area = rect.inset(4);

    let leading = match artwork.and_then(Artwork::pixels) {
        Some((size, pixels)) => {
            let radius = if matches!(artwork, Some(Artwork::Preview(_))) {
                3
            } else {
                0
            };
            Leading::Image(size, pixels, radius)
        }
        None if matches!(artwork, Some(Artwork::Program(None))) => {
            Leading::Icon(IconKind::Executable)
        }
        None => Leading::Icon(match result.artwork {
            Some(Source::App { .. }) => IconKind::GridLauncher,
            Some(Source::File(_)) => IconKind::File,
            None => IconKind::Folder,
        }),
    };

    let hint = selected.map(|verb| {
        let width = KeyHint::width(brush, "↵", verb);
        let pill = Rect::new(
            rect.right() - 18 - width,
            rect.y + 15,
            width,
            KeyHint::HEIGHT,
        );
        (pill, verb)
    });

    UiRow::new(area, &result.title)
        .style(Style::new(16, 500))
        .detail(&result.detail)
        .leading(leading)
        .reserve_right(hint.map_or(12, |(pill, _)| pill.width + 28))
        .pointer_tint(hover)
        .paint(brush, State::default());

    if let Some((pill, verb)) = hint {
        KeyHint::new(pill, "↵", verb).paint(brush);
    }
}
