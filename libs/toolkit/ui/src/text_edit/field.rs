use std::cell::Cell;

use crate::{Brush, Rect, Rgba, Scale, Text, TextStorage, text::Style};

use super::TextEdit;

/// Shared blink schedule and last painted caret bounds.
///
/// ```
/// let mut caret = stilra_ui::Caret::default();
/// let (deadline, _) = caret.advance(0, 1);
/// assert!(deadline.is_some());
/// caret.stop();
/// ```
#[derive(Default)]
pub struct Caret {
    rect: Cell<Option<Rect>>,
    start: Option<u64>,
    hidden: bool,
    idle: bool,
}

impl Caret {
    pub fn restart(&mut self, now: u64) {
        self.start = Some(now);
        self.hidden = false;
        self.idle = false;
    }

    pub fn advance(&mut self, now: u64, time_scale: u32) -> (Option<u64>, Option<Rect>) {
        if self.idle {
            return (None, None);
        }

        let start = *self.start.get_or_insert(now);
        let scale = u64::from(time_scale.max(1));
        let elapsed = now.saturating_sub(start).saturating_mul(scale);
        let period = 1_100_000_000;
        let on = period * 2 / 3;
        let idle = 10_000_000_000;
        let phase = elapsed % period;
        self.idle = elapsed >= idle;
        let hidden = !self.idle && phase >= on;
        let changed = std::mem::replace(&mut self.hidden, hidden) != hidden;
        let next = if phase < on { on } else { period };
        let deadline =
            (!self.idle).then(|| start + (elapsed - phase + next).min(idle).div_ceil(scale));

        (deadline, if changed { self.rect.get() } else { None })
    }

    pub fn stop(&mut self) {
        *self = Self::default();
    }

    pub fn idle(&self) -> bool {
        self.idle
    }

    pub(crate) fn paint(&self, brush: &mut Brush, rect: Rect, focused: bool) {
        if focused {
            self.rect.set(Some(rect));

            if !self.hidden {
                paint_caret(brush, rect, brush.theme.focus);
            }
        }
    }
}

impl<B: TextStorage> TextEdit<B> {
    /// Place or extend a selection at a field-relative pointer position.
    pub fn select_at(
        &mut self,
        text: &mut Text,
        style: Style,
        (area, scale): (Rect, Scale),
        x: i32,
        clicks: u8,
    ) {
        if clicks >= 3 {
            self.select_all();
            return;
        }

        let target = scale.physical(x) - scale.physical(area.x) + self.scroll.get();
        let mut left = 0;
        let value = self.value();
        let mut right = value.len();

        while left < right {
            let middle = value.floor_char_boundary(left + (right - left) / 2);
            let next = middle + value[middle..].chars().next().map_or(0, char::len_utf8);
            let mut measure = |end| {
                if B::TRANSIENT {
                    text.transient_label(&value[..end], style, area.height, scale)
                        .map_or(0, |label| label.advance())
                } else {
                    text.label(&value[..end], style, area.height, scale)
                        .map_or(0, |label| label.advance())
                }
            };

            let boundary = i64::from(measure(middle)) + i64::from(measure(next));

            if 2 * i64::from(target) < boundary {
                right = middle;
            } else {
                left = next;
            }
        }

        if clicks == 2 {
            self.select_word(left);
        } else {
            self.move_to(left, clicks == 0);
        }
    }

    pub(crate) fn paint_content(
        &self,
        brush: &mut Brush,
        (bounds, area): (Rect, Rect),
        style: Style,
        focused: bool,
        placeholder: &str,
    ) {
        let clip = brush.painter.clip();

        if area.is_empty() || !clip.intersects(area) {
            return;
        }

        let scale = brush.painter.scale();
        self.plain_geometry(bounds, area, scale, style);
        let value = self.value();
        let mut advance = |end| {
            if B::TRANSIENT {
                brush
                    .text
                    .transient_label(&value[..end], style, area.height, scale)
                    .map_or(0, |label| label.advance())
            } else {
                brush
                    .text
                    .label(&value[..end], style, area.height, scale)
                    .map_or(0, |label| label.advance())
            }
        };

        let cursor = advance(self.cursor);
        let (_, width) = scale.physical_span(area.x, area.width);
        let limit = (width - scale.physical(2)).max(0);
        let scroll = self.scroll.get().min(cursor).max(cursor - limit);
        self.scroll.set(scroll);
        let caret_x = area.x + scale.logical_ceil(cursor - scroll);
        let caret = caret_rect(area, caret_x);
        brush.painter.set_clip(clip.intersection(area));

        let selection = self.selection();

        if focused && !selection.is_empty() {
            let left = scale.logical_ceil((advance(selection.start) - scroll).max(0));
            let right = scale.logical_ceil((advance(selection.end) - scroll).max(0));
            let highlight = Rect::new(area.x + left, caret.y, right - left, caret.height);
            brush.painter.fill(highlight, 0, brush.theme.soft);
        }

        if value.is_empty() {
            brush.label_left(placeholder, style, area, brush.theme.text3);
        } else if B::TRANSIENT {
            if let Some(label) = brush.text.transient_label(value, style, area.height, scale) {
                label.draw_left(
                    &mut brush.painter.canvas,
                    area,
                    scroll,
                    brush.theme.text1,
                    scale,
                );
            }
        } else if let Some(label) = brush.text.label(value, style, area.height, scale) {
            label.draw_left(
                &mut brush.painter.canvas,
                area,
                scroll,
                brush.theme.text1,
                scale,
            );
        }

        self.caret.paint(brush, caret, focused);

        brush.painter.set_clip(clip);
    }

    pub(crate) fn paint_edit_caret(&self, brush: &mut Brush, caret: Rect, focused: bool) {
        self.caret.paint(brush, caret, focused);
    }

    pub(crate) fn scroll_mask(&self, cursor: usize, fit: usize) -> usize {
        let hidden = self
            .mask_scroll
            .get()
            .min(cursor)
            .max(cursor.saturating_sub(fit));
        self.mask_scroll.set(hidden);

        hidden
    }
}

pub(crate) fn caret_rect(area: Rect, x: i32) -> Rect {
    Rect::new(x, area.y + area.height / 5, 1, (area.height * 3 / 5).max(1))
}

pub(crate) fn paint_caret(brush: &mut Brush, caret: Rect, color: Rgba) {
    brush.painter.fill(caret, 0, color);
}
