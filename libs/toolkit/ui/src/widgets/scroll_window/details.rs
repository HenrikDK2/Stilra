use super::ScrollWindow;
use crate::widgets::PropertyRow;
use crate::{Brush, Rect, Scale, Text, text::Style};

const REFLOW_LIMIT: usize = 8192;
const BODY: Style = Style::new(13, 400);

/// Scroll a list of short properties followed by a full-width, potentially
/// sensitive value. Keep only byte offsets; shape visible lines transiently.
/// Supply the same immutable field list throughout the view's lifetime.
pub struct DetailList {
    breaks: Vec<usize>,
    layout: Option<(Rect, Scale, bool)>,
    pitch: i32,
    pub scroll: ScrollWindow,
}

impl Default for DetailList {
    fn default() -> Self {
        Self {
            breaks: Vec::new(),
            layout: None,
            pitch: 24,
            scroll: ScrollWindow::new(24, 1, 0),
        }
    }
}

impl DetailList {
    /// Prepare long input on its producer thread at the narrowest supported
    /// width. Resizing must not rescan multi-megabyte strings in the event loop.
    pub fn prepare(value: &str, minimum_width: i32, make_text: impl FnOnce() -> Text) -> Self {
        let mut list = Self::default();
        if value.len() > REFLOW_LIMIT {
            list.breaks = breaks(&mut make_text(), Scale::ONE, value, minimum_width);
        }
        list
    }

    /// Size the viewport to whole rows. On reflow retain the first visible
    /// byte or the end of the document when already scrolled to the bottom.
    pub fn layout(
        &mut self,
        text: &mut Text,
        scale: Scale,
        area: Rect,
        fields: &[(String, String)],
    ) -> i32 {
        let key = (area, scale, text.fonts_pending());
        let Some((_, value)) = fields.last() else {
            return 0;
        };
        let fixed = fields.len();
        self.pitch = if area.height < 24 * (fixed as i32 + 1) {
            20
        } else {
            24
        };
        let rows = (area.height / self.pitch).max(1) as usize;
        if self.layout != Some(key) {
            let at_end = self.scroll.max() > 0 && self.scroll.offset() == self.scroll.max();
            let first = self.scroll.first();
            let anchor = first
                .checked_sub(fixed)
                .and_then(|i| self.breaks.get(i))
                .copied();
            let same_width = self.layout.is_some_and(|(previous, factor, pending)| {
                previous.width == area.width && factor == scale && pending == key.2
            });
            if self.breaks.is_empty() || (!same_width && value.len() <= REFLOW_LIMIT) {
                self.breaks = breaks(text, scale, value, area.width);
            }
            let count = fixed + self.breaks.len() - 1;
            self.scroll = ScrollWindow::new(self.pitch, rows, count);
            let first = if at_end {
                count.saturating_sub(rows)
            } else if let Some(byte) = anchor {
                fixed
                    + self
                        .breaks
                        .partition_point(|&b| b <= byte)
                        .saturating_sub(1)
            } else {
                first
            };
            self.scroll.jump_to_row(first);
            self.layout = Some(key);
        }
        rows.min(fixed + self.breaks.len() - 1) as i32 * self.pitch
    }

    /// Redraw the final whole-row resting position even when the last
    /// fractional movement did not change the integer scroll offset.
    pub fn tick(&mut self, now: u64) -> (bool, bool) {
        let moving = self.scroll.animating();
        let (changed, more) = self.scroll.tick(now);
        (changed || (moving && !more), more)
    }

    pub fn pitch(&self) -> i32 {
        self.pitch
    }

    /// The last label is followed by the wrapped value on its own lines.
    pub fn paint(&self, brush: &mut Brush, area: Rect, fields: &[(String, String)]) {
        self.paint_with(brush, area, fields, |brush, index, right| {
            brush.label_right(&fields[index].1, BODY, right, brush.theme.text1);
        });
    }

    fn row(&self, area: Rect, index: usize) -> Rect {
        let top = if self.scroll.animating() {
            self.scroll.row_top(index)
        } else {
            (index as i32 - self.scroll.first() as i32) * self.pitch
        };
        Rect::new(area.x, area.y + top, area.width, self.pitch)
    }

    fn columns(row: Rect, text: &mut Text, name: &str) -> (Rect, Rect) {
        let width = text.measure(name, BODY) + 8;
        let right = Rect::new(row.x + width + 8, row.y, row.width - width - 8, row.height);
        (Rect { width, ..row }, right)
    }

    /// The wrapped last field can contain private text and never becomes a copy target.
    pub fn property_target(
        &self,
        text: &mut Text,
        area: Rect,
        fields: &[(String, String)],
        index: usize,
    ) -> Rect {
        let Some((name, value)) = fields
            .split_last()
            .and_then(|(_, public)| public.get(index))
        else {
            return Rect::default();
        };
        let row = self.row(area, index);
        let (_, right) = Self::columns(row, text, name);
        PropertyRow::value(right, value, index)
            .value_style(BODY)
            .target(text)
            .intersection(area)
    }

    /// Add property interactions to the short rows only.
    pub fn paint_properties(
        &self,
        brush: &mut Brush,
        area: Rect,
        fields: &[(String, String)],
        feedback: impl Fn(usize) -> (crate::interact::State, crate::widgets::CopyFeedback),
    ) {
        self.paint_with(brush, area, fields, |brush, index, right| {
            let (state, result) = feedback(index);
            PropertyRow::value(right, &fields[index].1, index)
                .value_style(BODY)
                .ink(brush.theme.text1)
                .feedback(result)
                .paint(brush, state);
        });
    }

    fn paint_with(
        &self,
        brush: &mut Brush,
        area: Rect,
        fields: &[(String, String)],
        paint_value: impl Fn(&mut Brush, usize, Rect),
    ) {
        let Some(((heading, value), properties)) = fields.split_last() else {
            return;
        };
        let scale = brush.painter.scale();
        let clip = brush.painter.clip();
        brush.painter.set_clip(area.intersection(clip));
        for index in self.scroll.visible() {
            let row = self.row(area, index);
            if !row.intersects(area) {
                continue;
            }
            if let Some((name, _)) = properties.get(index) {
                let (left, right) = Self::columns(row, brush.text, name);
                brush.label_left(name, BODY, left, brush.theme.text2);
                paint_value(brush, index, right);
            } else if index == properties.len() {
                brush.label_left(heading, BODY, row, brush.theme.text2);
            } else {
                let line = index - fields.len();
                let Some(range) = self.breaks.get(line..=line + 1) else {
                    continue;
                };
                if let Some(part) = value.get(range[0]..range[1])
                    && let Some(label) = brush.text.transient_label(part, BODY, self.pitch, scale)
                {
                    label.draw_left(&mut brush.painter.canvas, row, 0, brush.theme.text1, scale);
                }
            }
        }
        brush.painter.set_clip(clip);
        let track = Rect::new(area.right() + 12, area.y, 4, area.height);
        brush.scroll_thumb_feedback(track, self.scroll.offset(), self.scroll.max(), 0.48);
    }
}

// Shape only the small alphabet of printable ASCII once. Conservative rounded
// advances leave room for kerning. Avoid submitting an unbounded token or
// storing sensitive text as keys in the shared label cache.
fn breaks(text: &mut Text, scale: Scale, value: &str, width: i32) -> Vec<usize> {
    let mut advances = [0; 128];
    let limit = scale.physical(width) - 4;
    let mut lines = vec![0];
    let mut start = 0;
    let mut used = 0;
    let mut word = None;
    for (i, ch) in value.char_indices() {
        let width = if ch.is_ascii() {
            let advance = &mut advances[ch as usize];
            if *advance == 0 {
                *advance = text
                    .transient_label(ch.encode_utf8(&mut [0; 4]), BODY, 20, scale)
                    .map_or(scale.physical(BODY.px), |l| l.advance())
                    + 1;
            }
            *advance
        } else {
            scale.physical(BODY.px * 2)
        };
        if used + width > limit && i > start {
            let (cut, taken) = word
                .take()
                .filter(|&(_, w)| w >= limit / 2)
                .unwrap_or((i, used));
            lines.push(cut);
            start = cut;
            used -= taken;
        }
        used += width;
        if ch == ' ' {
            word = Some((i + 1, used));
        }
    }
    lines.push(value.len());
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_long_tokens_fit_without_losing_bytes_or_trailing_arguments() {
        let mut text = Text::new("Inter", "Noto Sans Mono");
        for repeats in [8, 320] {
            let value = format!("{} --tail", "WWW你好🔅:\\x80 pWg\"/mmm".repeat(repeats));
            let mut list =
                DetailList::prepare(&value, 400, || Text::new("Inter", "Noto Sans Mono"));
            let fields = [("Description".into(), value)];
            let value = &fields[0].1;
            for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
                for width in [400, 520] {
                    let room = Rect::new(0, 0, width, 228);
                    list.layout(&mut text, scale, room, &fields);
                    assert_eq!(list.breaks.first(), Some(&0));
                    assert_eq!(list.breaks.last(), Some(&value.len()));
                    for pair in list.breaks.windows(2) {
                        let part = &value[pair[0]..pair[1]];
                        assert!(!part.is_empty());
                        let label = text.label(part, BODY, list.pitch(), scale).unwrap();
                        assert!(label.width() <= scale.physical(width), "{scale:?} {width}");
                    }
                    let storage = list.breaks.as_ptr();
                    list.layout(
                        &mut text,
                        scale,
                        Rect {
                            height: 460,
                            ..room
                        },
                        &fields,
                    );
                    assert_eq!(storage, list.breaks.as_ptr());
                }
            }
        }
    }
}
