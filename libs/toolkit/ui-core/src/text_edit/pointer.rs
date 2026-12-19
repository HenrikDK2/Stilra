use std::cell::Cell;

use crate::{Rect, Scale, Text, TextStorage, text::Style};

use super::{EditSelection, TextEdit};

const MULTI_CLICK_NS: u64 = 400_000_000;

/// Pointer actions for a single-line text edit.
///
/// ```
/// let press = stilra_ui_core::FieldPointer::Press { x: 12, y: 8 };
/// ```
pub enum FieldPointer {
    Press {
        x: i32,
        y: i32,
    },
    Drag {
        x: i32,
    },
    /// Pointer motion with both coordinates, for edits that wrap over several lines.
    Moved {
        x: i32,
        y: i32,
    },
    Release,
    Leave,
}

#[derive(Clone, Copy)]
pub(super) enum Content {
    Wrapped {
        label: Rect,
        scale: Scale,
    },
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
    pub(super) layout: Cell<Option<(Rect, Content)>>,
    click: Option<Click>,
    dragging: bool,
}

struct Click {
    x: i32,
    y: i32,
    monotonic_ns: u64,
    count: u8,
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

    pub fn pointer(&mut self, text: &mut Text, event: FieldPointer, monotonic_ns: u64) -> bool {
        let Some((bounds, content)) = self.pointer.layout.get() else {
            return false;
        };

        let (x, y, count) = match event {
            FieldPointer::Press { x, y } if bounds.contains(x, y) => {
                let count = self
                    .pointer
                    .click
                    .as_ref()
                    .filter(|click| {
                        x.abs_diff(click.x) <= 4
                            && y.abs_diff(click.y) <= 4
                            && monotonic_ns.saturating_sub(click.monotonic_ns) <= MULTI_CLICK_NS
                    })
                    .map_or(1, |click| click.count % 3 + 1);
                self.pointer.click = Some(Click {
                    x,
                    y,
                    monotonic_ns,
                    count,
                });
                self.pointer.dragging = count == 1;
                (x, y, count)
            }
            FieldPointer::Drag { x } if self.pointer.dragging => (x, bounds.y, 0),
            FieldPointer::Moved { x, y } if self.pointer.dragging => (x, y, 0),
            FieldPointer::Release | FieldPointer::Leave => {
                return std::mem::take(&mut self.pointer.dragging);
            }
            _ => return false,
        };

        match content {
            Content::Wrapped { label, scale } => {
                self.select_wrapped(text, (label, scale), (x, y), count)
            }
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
                    _ => self.move_to(index, EditSelection::from(count == 0)),
                }
            }
        }

        self.restart_caret(monotonic_ns);

        true
    }

    pub(super) fn plain_geometry(&self, bounds: Rect, area: Rect, scale: Scale, style: Style) {
        self.pointer
            .layout
            .set(Some((bounds, Content::Plain { area, scale, style })));
    }

    pub fn mask_geometry(&self, bounds: Rect, origin: i32, stride: i32, hidden: usize) {
        self.pointer.layout.set(Some((
            bounds,
            Content::Mask {
                origin,
                stride,
                hidden,
            },
        )));
    }

    /// Runs `paint` without overwriting the cached pointer layout, so painting an
    /// unfocused mirror of the same field on another monitor does not clobber the
    /// focused monitor's hit-testing coordinates.
    pub fn preserve_pointer_layout<R>(&self, paint: impl FnOnce() -> R) -> R {
        let saved = self.pointer.layout.get();
        let result = paint();
        self.pointer.layout.set(saved);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_pointer_layout_keeps_focused_screen_bounds() {
        let edit = TextEdit::default();
        let focused = Rect::new(100, 200, 300, 40);
        let unfocused = Rect::new(800, 900, 300, 40);

        edit.mask_geometry(focused, 110, 12, 0);
        edit.preserve_pointer_layout(|| {
            edit.mask_geometry(unfocused, 810, 12, 0);
        });

        assert!(edit.pointer_over(150, 220));
        assert!(!edit.pointer_over(850, 920));
    }
}
