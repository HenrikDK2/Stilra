use std::cell::Cell;

use crate::{Brush, Rect, Rgba, Scale, Text, TextStorage, text::Style};

use super::{EditSelection, TextEdit};

const BLINK_PERIOD_NS: u64 = 1_100_000_000;
const BLINK_VISIBLE_NS: u64 = BLINK_PERIOD_NS * 2 / 3;
const BLINK_IDLE_NS: u64 = 10_000_000_000;

/// Longest value a field holds.
const MAX_VALUE_BYTES: usize = 4096;

/// The head of `value` that fits beside `retained` bytes already in the field, cut at a
/// character boundary. Reject an insertion if even its first character cannot fit,
/// so replacing a selection does not turn into an unintended deletion.
pub(super) fn fit_room(value: &str, retained: usize) -> Option<&str> {
    let room = MAX_VALUE_BYTES.saturating_sub(retained);
    let end = value.floor_char_boundary(room);

    (value.is_empty() || end > 0).then_some(&value[..end])
}

/// Shared blink schedule and last painted caret bounds.
///
/// ```text
/// let mut caret = stilra_ui_core::Caret::default();
/// let (deadline, _) = caret.advance(0, 1);
/// assert!(deadline.is_some());
/// caret.stop();
/// ```
#[derive(Default)]
pub struct Caret {
    rect: Cell<Option<Rect>>,
    start_monotonic_ns: Option<u64>,
    hidden: bool,
    idle: bool,
}

impl Caret {
    pub fn restart(&mut self, monotonic_ns: u64) {
        self.start_monotonic_ns = Some(monotonic_ns);
        self.hidden = false;
        self.idle = false;
    }

    /// Return the next monotonic deadline in nanoseconds and any caret damage.
    pub fn advance(&mut self, monotonic_ns: u64, time_scale: u32) -> (Option<u64>, Option<Rect>) {
        if self.idle {
            return (None, None);
        }

        let start = *self.start_monotonic_ns.get_or_insert(monotonic_ns);
        let scale = u64::from(time_scale.max(1));
        let elapsed_ns = monotonic_ns.saturating_sub(start).saturating_mul(scale);
        let phase_ns = elapsed_ns % BLINK_PERIOD_NS;
        self.idle = elapsed_ns >= BLINK_IDLE_NS;
        let hidden = !self.idle && phase_ns >= BLINK_VISIBLE_NS;
        let changed = std::mem::replace(&mut self.hidden, hidden) != hidden;
        let deadline = (!self.idle).then(|| {
            let next_phase_ns = if phase_ns < BLINK_VISIBLE_NS {
                BLINK_VISIBLE_NS
            } else {
                BLINK_PERIOD_NS
            };
            let offset_ns = (elapsed_ns - phase_ns + next_phase_ns).min(BLINK_IDLE_NS);
            start.saturating_add(offset_ns.div_ceil(scale))
        });

        (deadline, if changed { self.rect.get() } else { None })
    }

    pub fn stop(&mut self) {
        *self = Self::default();
    }

    pub fn idle(&self) -> bool {
        self.idle
    }

    pub fn paint(&self, brush: &mut Brush, rect: Rect, focused: bool) {
        self.paint_with(brush, rect, focused, brush.theme.focus);
    }

    pub fn paint_with(&self, brush: &mut Brush, rect: Rect, focused: bool, color: Rgba) {
        if focused {
            self.rect.set(Some(rect));

            if !self.hidden {
                paint_caret(brush, rect, color);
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

            // Select the word under the pointer, even past the glyph midpoint.
            let before = if clicks == 2 {
                target < measure(next)
            } else {
                2 * i64::from(target) < i64::from(measure(middle)) + i64::from(measure(next))
            };

            if before {
                right = middle;
            } else {
                left = next;
            }
        }

        if clicks == 2 {
            self.select_word(left);
        } else {
            self.move_to(left, EditSelection::from(clicks == 0));
        }
    }

    pub(super) fn select_word(&mut self, position: usize) {
        let word = |character: char| character.is_alphanumeric() || character == '_';
        let class = self.value()[position..]
            .chars()
            .next()
            .or_else(|| self.value()[..position].chars().next_back())
            .is_some_and(word);
        let left: usize = self.value()[..position]
            .chars()
            .rev()
            .take_while(|character| word(*character) == class)
            .map(char::len_utf8)
            .sum();
        let right: usize = self.value()[position..]
            .chars()
            .take_while(|character| word(*character) == class)
            .map(char::len_utf8)
            .sum();
        self.anchor = position - left;
        self.upstream = false;
        self.cursor = position + right;
    }

    pub fn paint_content(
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
        let mut scroll = self.scroll.get().min(cursor).max(cursor - limit);
        if scroll > 0 {
            let total = if self.cursor == value.len() {
                cursor
            } else {
                advance(value.len())
            };
            scroll = scroll.min((total - limit).max(0));
        }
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

    pub fn paint_edit_caret(&self, brush: &mut Brush, caret: Rect, focused: bool) {
        self.caret.paint(brush, caret, focused);
    }

    pub fn scroll_mask(&self, cursor: usize, fit: usize) -> usize {
        let hidden = self
            .mask_scroll
            .get()
            .min(self.value().chars().count().saturating_sub(fit))
            .min(cursor)
            .max(cursor.saturating_sub(fit));
        self.mask_scroll.set(hidden);

        hidden
    }
}

pub fn caret_rect(area: Rect, x: i32) -> Rect {
    Rect::new(x, area.y + area.height / 5, 1, (area.height * 3 / 5).max(1))
}

pub fn paint_caret(brush: &mut Brush, caret: Rect, color: Rgba) {
    brush.painter.fill(caret, 0, color);
}

#[test]
fn expanding_a_masked_field_restores_the_start() {
    let edit = TextEdit::new("abcdef".into(), 0);
    assert_eq!(edit.scroll_mask(6, 2), 4);
    assert_eq!(edit.scroll_mask(5, 4), 2);
    assert_eq!(edit.scroll_mask(5, 8), 0);
}
