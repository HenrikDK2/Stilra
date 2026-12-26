use std::ops::Range;

use crate::{
    Brush, Rect, Scale, Text, TextStorage,
    widgets::{CAPTION_INSET, CAPTION_LINE, CAPTION_PAD, CAPTION_STYLE, paint_pill, wrap_lines},
};

use super::{EditSelection, TextEdit};
use crate::widgets::paint_caption_line;

struct Row {
    bytes: Range<usize>,
    x: i32,
    width: i32,
}

fn advance(text: &mut Text, value: &str, scale: Scale) -> i32 {
    text.label(value, CAPTION_STYLE, CAPTION_LINE, scale)
        .map_or(0, |label| scale.logical_ceil(label.advance()))
}

impl<B: TextStorage> TextEdit<B> {
    fn rows(&self, text: &mut Text, label: Rect, scale: Scale) -> Vec<Row> {
        let inner = Rect::new(
            label.x + CAPTION_INSET,
            label.y,
            (label.width - 2 * CAPTION_INSET).max(0),
            CAPTION_LINE,
        );
        let value = self.value();

        wrap_lines(text, value, inner.width, scale)
            .into_iter()
            .map(|bytes| {
                let width = advance(text, value[bytes.clone()].trim_end(), scale);

                Row {
                    x: inner.x + (inner.width - width) / 2,
                    width,
                    bytes,
                }
            })
            .collect()
    }

    fn row_of(&self, rows: &[Row], position: usize) -> usize {
        rows.iter()
            .rposition(|row| {
                row.bytes.start < position || (!self.upstream && row.bytes.start == position)
            })
            .unwrap_or(0)
    }

    fn column_x(&self, text: &mut Text, rows: &[Row], position: usize, scale: Scale) -> i32 {
        let row = &rows[self.row_of(rows, position)];
        let value = self.value()[row.bytes.clone()].trim_end();
        let end = (position - row.bytes.start).min(value.len());

        row.x + advance(text, &value[..end], scale)
    }

    /// Number of lines the value wraps to in a caption label of this width.
    pub fn wrapped_lines(&self, text: &mut Text, label_width: i32, scale: Scale) -> usize {
        let width = (label_width - 2 * CAPTION_INSET).max(0);

        wrap_lines(text, self.value(), width, scale).len()
    }

    /// Paint the value as the wrapped caption it will become: an accent pill with every
    /// line centered, the selection highlighted and the caret in the line it sits on.
    pub fn paint_wrapped(&self, brush: &mut Brush, label: Rect, focused: bool) {
        let scale = brush.painter.scale();
        let rows = self.rows(brush.text, label, scale);
        self.pointer.layout.set(Some((
            Rect::new(
                label.x,
                label.y,
                label.width,
                rows.len() as i32 * CAPTION_LINE,
            ),
            super::pointer::Content::Wrapped { label, scale },
        )));
        let widest = rows.iter().map(|row| row.width).max().unwrap_or(0) + 2;
        let pill_width = (widest + 2 * CAPTION_INSET).min(label.width);
        let pill = Rect::new(
            label.x + (label.width - pill_width) / 2,
            label.y - CAPTION_PAD,
            pill_width,
            rows.len() as i32 * CAPTION_LINE + 2 * CAPTION_PAD,
        );
        let ink = brush.theme.text1;
        let inverse = brush.theme.ink;
        paint_pill(brush.painter, brush.theme, pill, 1.0);
        let selection = self.selection();
        let value = self.value();

        for (index, row) in rows.iter().enumerate() {
            let y = label.y + index as i32 * CAPTION_LINE;
            let text = value[row.bytes.clone()].trim_end();
            let from = selection.start.max(row.bytes.start);
            let to = selection.end.min(row.bytes.start + text.len());

            let area = Rect::new(row.x, y, row.width + 2, CAPTION_LINE);
            paint_caption_line(brush, text, area, ink, true);

            if focused && from < to {
                // Selected text inverts: light highlight with the on-accent ink over it.
                let left = row.x + advance(brush.text, &value[row.bytes.start..from], scale);
                let right = row.x + advance(brush.text, &value[row.bytes.start..to], scale);
                let highlight = Rect::new(left, y + 1, right - left, CAPTION_LINE - 2);
                let clip = brush.painter.clip();
                brush.painter.fill(highlight, 3, brush.theme.accent);
                brush.painter.set_clip(clip.intersection(highlight));
                paint_caption_line(brush, text, area, inverse, true);
                brush.painter.set_clip(clip);
            }
        }

        let row = self.row_of(&rows, self.cursor);
        let x = self.column_x(brush.text, &rows, self.cursor, scale);
        let y = label.y + row as i32 * CAPTION_LINE;
        let caret = Rect::new(x, y + 2, 2, CAPTION_LINE - 4);
        self.caret.paint_with(brush, caret, focused, ink);
    }

    /// Nearest caret, or the character under the pointer for word selection.
    fn wrapped_hit(
        &self,
        text: &mut Text,
        label: Rect,
        scale: Scale,
        (x, y): (i32, i32),
        word: bool,
    ) -> (usize, bool) {
        let rows = self.rows(text, label, scale);
        let index = ((y - label.y).div_euclid(CAPTION_LINE)).clamp(0, rows.len() as i32 - 1);
        let row = &rows[index as usize];
        let value = self.value();
        let line = value[row.bytes.clone()].trim_end();
        let mut best = (i32::MAX, row.bytes.start);

        for offset in line
            .char_indices()
            .map(|(at, _)| at)
            .chain(std::iter::once(line.len()))
        {
            let edge = row.x + advance(text, &line[..offset], scale);

            if word && edge > x {
                break;
            }

            let distance = (edge - x).abs();

            if distance < best.0 {
                best = (distance, row.bytes.start + offset);
            }
        }

        (best.1, best.1 == row.bytes.end && !row.bytes.is_empty())
    }

    pub(super) fn select_wrapped(
        &mut self,
        text: &mut Text,
        (label, scale): (Rect, Scale),
        (x, y): (i32, i32),
        clicks: u8,
    ) {
        if clicks >= 3 {
            self.select_all();
            return;
        }

        let (position, upstream) = self.wrapped_hit(text, label, scale, (x, y), clicks == 2);

        if clicks == 2 {
            self.select_word(position);
        } else {
            self.move_to(position, EditSelection::from(clicks == 0));
            self.upstream = upstream;
        }
    }

    fn wrapped_geometry(&self) -> Option<(Rect, Scale)> {
        match self.pointer.layout.get()?.1 {
            super::pointer::Content::Wrapped { label, scale } => Some((label, scale)),
            _ => None,
        }
    }

    /// Move the caret to the same column in the line above or below. Returns false when the
    /// value is not painted wrapped, so the caller can fall back to single-line behavior.
    pub fn move_vertical(&mut self, text: &mut Text, down: bool, extend: bool) -> bool {
        let Some((label, scale)) = self.wrapped_geometry() else {
            return false;
        };

        let rows = self.rows(text, label, scale);
        let row = self.row_of(&rows, self.cursor);
        let selection = EditSelection::from(extend);
        let target = if down { row + 1 } else { row.wrapping_sub(1) };

        if target >= rows.len() {
            let edge = if down { self.value().len() } else { 0 };
            self.move_to(edge, selection);
            return true;
        }

        let x = self.column_x(text, &rows, self.cursor, scale);
        let y = label.y + target as i32 * CAPTION_LINE;
        let (position, upstream) = self.wrapped_hit(text, label, scale, (x, y), false);
        self.move_to(position, selection);
        self.upstream = upstream;

        true
    }

    /// Move to the start or end of the painted line holding the caret.
    pub fn move_line_edge(&mut self, text: &mut Text, end: bool, extend: bool) -> bool {
        let Some((label, scale)) = self.wrapped_geometry() else {
            return false;
        };

        let rows = self.rows(text, label, scale);
        let row = &rows[self.row_of(&rows, self.cursor)];

        let position = if end {
            row.bytes.start + self.value()[row.bytes.clone()].trim_end().len()
        } else {
            row.bytes.start
        };
        self.move_to(position, EditSelection::from(extend));
        self.upstream = end && position == row.bytes.end;

        true
    }
}

#[test]
fn repeated_end_and_vertical_motion_keep_visual_affinity() {
    let mut text = Text::hermetic();
    for value in ["WWWWWWWWWWWW", "WW WW WW WW "] {
        let mut edit = TextEdit::new(value.into(), 0);
        let width = advance(&mut text, "WW ", Scale::ONE) + 2 * CAPTION_INSET + 2;
        let label = Rect::new(0, 0, width, 100);
        edit.pointer.layout.set(Some((
            label,
            super::pointer::Content::Wrapped {
                label,
                scale: Scale::ONE,
            },
        )));
        let rows = edit.rows(&mut text, label, Scale::ONE);
        let first = value[rows[0].bytes.clone()].trim_end().len();
        for _ in 0..2 {
            assert!(edit.move_line_edge(&mut text, true, true));
            assert_eq!(edit.selection(), 0..first);
        }

        assert!(edit.move_vertical(&mut text, true, false));
        assert!(edit.move_line_edge(&mut text, false, false));
        assert_eq!(edit.cursor(), rows[1].bytes.start);
    }
}
