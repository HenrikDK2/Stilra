use stilra_ui::{Painter, Rect, Rgba, Shapes, Text, text::Style};

pub mod effect;
mod history;
mod mark;
#[cfg(test)]
mod tests;

use history::History;
use mark::Mark;

/// Undo and redo availability for toolbar painting and input.
#[derive(Clone, Copy, Default)]
pub struct HistoryAvailability {
    pub undo: bool,
    pub redo: bool,
}

/// One annotation operation, edited in source pixel coordinates.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Arrow,
    Rectangle,
    Ellipse,
    Pen,
    Highlighter,
    Text,
    Blur,
    Pixelate,
}

impl Tool {
    #[inline]
    pub fn effect(self) -> bool {
        matches!(self, Self::Blur | Self::Pixelate)
    }
}

pub type Point = (i32, i32);

/// Committed marks and a pending gesture. Undo/redo keeps source pixels immutable.
#[derive(Default)]
pub struct Annotations {
    marks: Vec<Mark>,
    history: History,
    selected: Option<usize>,
    preview: Option<Mark>,
}

impl Annotations {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.marks.is_empty() && self.preview.is_none()
    }

    pub fn begin(&mut self, tool: Tool, point: Point, color: Rgba, width: i32) {
        self.selected = None;
        self.preview = Some(Mark {
            tool,
            points: vec![point],
            color,
            width,
            text: String::new(),
        });
    }

    #[inline]
    pub fn active(&self) -> bool {
        self.preview.is_some()
    }

    pub fn motion(&mut self, point: Point) {
        let Some(mark) = &mut self.preview else {
            return;
        };

        if matches!(mark.tool, Tool::Pen | Tool::Highlighter) || mark.points.len() == 1 {
            if mark.points.last() != Some(&point) {
                mark.points.push(point);
            }
        } else {
            mark.points[1] = point;
        }
    }

    pub fn finish(&mut self, text: String) {
        if let Some(mut mark) = self.preview.take() {
            mark.text = text;

            if (mark.tool == Tool::Text && mark.text.is_empty())
                || (mark.tool.effect() && mark.area().is_empty())
            {
                return;
            }

            self.history.add(&mut self.marks, mark);
        }
    }

    pub fn cancel(&mut self) {
        self.preview = None;
    }

    pub fn undo(&mut self) {
        self.history.undo(&mut self.marks);
        self.selected = None;
    }

    pub fn redo(&mut self) {
        self.history.redo(&mut self.marks);
        self.selected = None;
    }

    #[inline]
    pub fn available(&self) -> HistoryAvailability {
        self.history.available()
    }

    pub fn select(&mut self, point: Point) -> Option<(Tool, Rgba, i32)> {
        self.selected = self.marks.iter().rposition(|mark| mark.hit(point));
        let mark = &self.marks[self.selected?];

        Some((mark.tool, mark.color, mark.width))
    }

    pub fn selected(&self) -> Option<(Rect, Tool)> {
        let mark = &self.marks[self.selected?];

        Some((mark.outline(), mark.tool))
    }

    pub fn restyle(&mut self, color: Rgba, width: i32) {
        if let Some(index) = self.selected {
            self.history.restyle(&mut self.marks, index, color, width);
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected = None;
    }

    pub fn render(&self, pixels: &mut [u32], bounds: Rect, text: &mut Text) {
        let mut shapes = Shapes::default();
        let mut scratch = Vec::new();
        self.render_with(pixels, bounds, &mut shapes, &mut scratch, text);
    }

    /// Renders all committed marks and the active preview, reusing caller-owned
    /// `shapes` and blur `scratch` buffers to avoid per-frame allocations.
    pub fn render_with(
        &self,
        pixels: &mut [u32],
        bounds: Rect,
        shapes: &mut Shapes,
        scratch: &mut Vec<u32>,
        text: &mut Text,
    ) {
        for mark in self.marks.iter().chain(self.preview.iter()) {
            if matches!(mark.tool, Tool::Blur | Tool::Pixelate) {
                effect::apply_with_scratch(
                    pixels,
                    bounds,
                    mark.area(),
                    mark.width,
                    mark.tool,
                    scratch,
                );
                continue;
            }

            let mut painter = Painter::new(pixels, (bounds.width, bounds.height), 1, shapes);

            if mark.tool == Tool::Text {
                let (x, y) = mark.points[0];
                painter.label_left(
                    text,
                    &mark.text,
                    Style::new(mark.width + 14, 600),
                    Rect::new(x, y, bounds.right() - x, mark.width + 20),
                    mark.color,
                );
            } else {
                mark.stroke(&mut painter, bounds);
            }
        }
    }
}
