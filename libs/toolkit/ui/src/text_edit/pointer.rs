use std::cell::Cell;

use crate::{Rect, Scale, Text, TextStorage, text::Style};

use super::TextEdit;

/// Pointer actions for a single-line text edit.
///
/// ```
/// let press = stilra_ui::FieldPointer::Press { x: 12, y: 8 };
/// ```
pub enum FieldPointer {
    Press { x: i32, y: i32 },
    Drag { x: i32 },
    Release,
    Leave,
}

#[derive(Clone, Copy)]
enum Content {
    Plain {
        area: Rect,
        scale: Scale,
        style: Style,
    },
    Mask {
        origin: i32,
        stride: i32,
        hidden: usize,
    },
}

#[derive(Default)]
pub(super) struct PointerState {
    layout: Cell<Option<(Rect, Content)>>,
    click: Option<(i32, i32, u64, u8)>,
    dragging: bool,
}

impl<B: TextStorage> TextEdit<B> {
    /// An active selection drag keeps the text cursor across neighboring controls.
    pub fn pointer_dragging(&self) -> bool {
        self.pointer.dragging
    }

    /// Whether this point is inside the field or a text selection is being dragged.
    pub fn pointer_over(&self, x: i32, y: i32) -> bool {
        self.pointer.dragging
            || self
                .pointer
                .layout
                .get()
                .is_some_and(|(bounds, _)| bounds.contains(x, y))
    }

    pub fn pointer(&mut self, text: &mut Text, event: FieldPointer, now: u64) -> bool {
        let Some((bounds, content)) = self.pointer.layout.get() else {
            return false;
        };

        let (x, count) = match event {
            FieldPointer::Press { x, y } if bounds.contains(x, y) => {
                let count = self
                    .pointer
                    .click
                    .filter(|&(last_x, last_y, time, _)| {
                        x.abs_diff(last_x) <= 4
                            && y.abs_diff(last_y) <= 4
                            && now.saturating_sub(time) <= 400_000_000
                    })
                    .map_or(1, |(_, _, _, count)| count % 3 + 1);
                self.pointer.click = Some((x, y, now, count));
                self.pointer.dragging = count == 1;
                (x, count)
            }
            FieldPointer::Drag { x } if self.pointer.dragging => (x, 0),
            FieldPointer::Release | FieldPointer::Leave => {
                return std::mem::take(&mut self.pointer.dragging);
            }
            _ => return false,
        };

        match content {
            Content::Plain { area, scale, style } => {
                self.select_at(text, style, (area, scale), x, count)
            }
            Content::Mask {
                origin,
                stride,
                hidden,
            } => {
                let slot = (hidden as i32 + (x - origin + stride / 2).div_euclid(stride)).max(0);
                let index = self
                    .value()
                    .char_indices()
                    .nth(slot as usize)
                    .map_or(self.value().len(), |(index, _)| index);
                match count {
                    3 => self.select_all(),
                    2 => self.select_word(index),
                    _ => self.move_to(index, count == 0),
                }
            }
        }

        self.restart_caret(now);

        true
    }

    pub(super) fn plain_geometry(&self, bounds: Rect, area: Rect, scale: Scale, style: Style) {
        self.pointer
            .layout
            .set(Some((bounds, Content::Plain { area, scale, style })));
    }

    pub(crate) fn mask_geometry(&self, bounds: Rect, origin: i32, stride: i32, hidden: usize) {
        self.pointer.layout.set(Some((
            bounds,
            Content::Mask {
                origin,
                stride,
                hidden,
            },
        )));
    }
}
