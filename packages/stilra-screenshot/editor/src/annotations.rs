use stilra_raster::{Cap, Color, Mask, Path};
use stilra_ui::{Painter, Rect, Rgba, Text, text::Style};

mod effect;
mod history;
#[cfg(test)]
mod tests;

use history::History;

/// Undo and redo availability for toolbar painting and input.
#[derive(Clone, Copy, Default)]
pub(super) struct HistoryAvailability {
    pub undo: bool,
    pub redo: bool,
}

/// One annotation operation, edited in source pixel coordinates.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tool {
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
    pub(super) fn effect(self) -> bool {
        matches!(self, Self::Blur | Self::Pixelate)
    }
}

pub(super) type Point = (i32, i32);

struct Mark {
    tool: Tool,
    points: Vec<Point>,
    color: Rgba,
    width: i32,
    text: String,
}

/// Committed marks and a pending gesture. Undo/redo keeps source pixels immutable.
#[derive(Default)]
pub(super) struct Annotations {
    marks: Vec<Mark>,
    history: History,
    selected: Option<usize>,
    preview: Option<Mark>,
}

impl Annotations {
    pub(super) fn is_empty(&self) -> bool {
        self.marks.is_empty() && self.preview.is_none()
    }

    pub(super) fn begin(&mut self, tool: Tool, point: Point, color: Rgba, width: i32) {
        self.selected = None;
        self.preview = Some(Mark {
            tool,
            points: vec![point],
            color,
            width,
            text: String::new(),
        });
    }

    pub(super) fn active(&self) -> bool {
        self.preview.is_some()
    }

    pub(super) fn motion(&mut self, point: Point) {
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

    pub(super) fn finish(&mut self, text: String) {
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

    pub(super) fn cancel(&mut self) {
        self.preview = None;
    }

    pub(super) fn undo(&mut self) {
        self.history.undo(&mut self.marks);
        self.selected = None;
    }

    pub(super) fn redo(&mut self) {
        self.history.redo(&mut self.marks);
        self.selected = None;
    }

    pub(super) fn available(&self) -> HistoryAvailability {
        self.history.available()
    }

    pub(super) fn select(&mut self, point: Point) -> Option<(Tool, Rgba, i32)> {
        self.selected = self.marks.iter().rposition(|mark| mark.hit(point));
        let mark = &self.marks[self.selected?];

        Some((mark.tool, mark.color, mark.width))
    }

    pub(super) fn selected(&self) -> Option<(Rect, Tool)> {
        let mark = &self.marks[self.selected?];

        Some((mark.outline(), mark.tool))
    }

    pub(super) fn restyle(&mut self, color: Rgba, width: i32) {
        if let Some(index) = self.selected {
            self.history.restyle(&mut self.marks, index, color, width);
        }
    }

    pub(super) fn clear_selection(&mut self) {
        self.selected = None;
    }

    pub(super) fn render(&self, pixels: &mut [u32], bounds: Rect, text: &mut Text) {
        let mut shapes = stilra_ui::Shapes::default();

        for mark in self.marks.iter().chain(self.preview.iter()) {
            if matches!(mark.tool, Tool::Blur | Tool::Pixelate) {
                effect::apply(pixels, bounds, mark.area(), mark.width, mark.tool);
                continue;
            }

            let mut painter = Painter::new(pixels, (bounds.width, bounds.height), 1, &mut shapes);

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

impl Mark {
    fn hit(&self, (x, y): Point) -> bool {
        if !self.outline().contains(x, y) {
            return false;
        }

        if matches!(self.tool, Tool::Highlighter | Tool::Arrow) {
            return self
                .mask(Rect::new(x, y, 1, 1))
                .is_some_and(|(_, mask, _)| mask.pixels[0] != 0);
        }
        true
    }
    fn outline(&self) -> Rect {
        let (x, y) = self.points[0];

        if self.tool == Tool::Text {
            let chars = i32::try_from(self.text.chars().count()).unwrap_or(i32::MAX);
            return Rect::new(
                x,
                y,
                self.width.saturating_add(14).saturating_mul(chars),
                self.width.saturating_add(20),
            );
        }

        self.points
            .iter()
            .fold(self.area(), |area, &(x, y)| {
                area.union(Rect::new(x, y, 1, 1))
            })
            .inset(-match self.tool {
                Tool::Arrow => self.width * 5,
                Tool::Highlighter => self.width * 2,
                _ => self.width.max(4),
            })
    }

    fn area(&self) -> Rect {
        let (x, y) = self.points[0];
        let (end_x, end_y) = self.points[self.points.len() - 1];

        let inclusive = i32::from(self.tool.effect() && self.points.len() > 1);
        Rect::from_edges(
            x.min(end_x),
            y.min(end_y),
            x.max(end_x) + inclusive,
            y.max(end_y) + inclusive,
        )
    }

    fn stroke(&self, painter: &mut Painter<'_>, bounds: Rect) {
        if let Some((area, mask, color)) = self.mask(bounds) {
            painter
                .canvas
                .composite(&mask, area.x, area.y, Color::from(color));
        }
    }
    fn mask(&self, bounds: Rect) -> Option<(Rect, Mask, Rgba)> {
        let (width, color) = if self.tool == Tool::Highlighter {
            (
                self.width * 4,
                Rgba {
                    alpha: 88,
                    ..self.color
                },
            )
        } else {
            (self.width, self.color)
        };
        let (x, y) = self.points[0];
        let (end_x, end_y) = self.points[self.points.len() - 1];
        let mut area = self.area();

        for &(point_x, point_y) in &self.points {
            area = area.union(Rect::new(point_x, point_y, 1, 1));
        }

        let area = area.inset(-width * 5).intersection(bounds);

        if area.is_empty() {
            return None;
        }

        let local = |(x, y): Point| ((x - area.x) as f32, (y - area.y) as f32);
        let mut path = Path::new();
        let start = local((x, y));
        let end = local((end_x, end_y));

        match self.tool {
            Tool::Rectangle | Tool::Ellipse => self.shape(&mut path, area),
            Tool::Arrow => arrow(&mut path, start, end, width as f32),
            _ => {
                path.move_to(start.0, start.1);

                for &point in &self.points[1..] {
                    let (x, y) = local(point);
                    path.line_to(x, y);
                }
            }
        }

        let mut mask = Mask::new(area.width as usize, area.height as usize);

        if start == end && self.points.len() == 1 {
            path.circle(start.0, start.1, width as f32 / 2.0);
            mask.fill(&path, stilra_raster::FillRule::NonZero);
        } else {
            mask.stroke(&path, width as f32, Cap::Round);
        }

        Some((area, mask, color))
    }

    fn shape(&self, path: &mut Path, area: Rect) {
        let shape = self.area().offset(-area.x, -area.y);

        if self.tool == Tool::Rectangle {
            path.rounded_rect(
                shape.x as f32,
                shape.y as f32,
                shape.width as f32,
                shape.height as f32,
                [0.0; 4],
            );
            return;
        }

        let (x, y) = shape.center();

        for step in 0..64 {
            let angle = std::f32::consts::TAU * step as f32 / 64.0;
            let (sine, cosine) = angle.sin_cos();
            let point = (
                x as f32 + cosine * shape.width as f32 / 2.0,
                y as f32 + sine * shape.height as f32 / 2.0,
            );

            if step == 0 {
                path.move_to(point.0, point.1);
            } else {
                path.line_to(point.0, point.1);
            }
        }

        path.close();
    }
}

fn arrow(path: &mut Path, start: (f32, f32), end: (f32, f32), width: f32) {
    let angle = (end.1 - start.1).atan2(end.0 - start.0);
    let head = width * 4.0;
    path.move_to(start.0, start.1);
    path.line_to(end.0, end.1);

    for angle in [angle - 0.55, angle + 0.55] {
        path.move_to(end.0, end.1);
        path.line_to(end.0 - head * angle.cos(), end.1 - head * angle.sin());
    }
}
