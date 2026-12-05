//! Region tool: drag out, move, resize and nudge a rectangle inside bounds;
//! scrim, thirds grid, handles and size pill. Knows nothing of sharing.
use super::painter::Painter;
use stilra_raster::Color;
use stilra_ui::{Rect, Rgba, text::Style};

/// Smallest shareable region edge.
pub const MIN_SIZE: i32 = 64;

const HANDLE: i32 = 10;
const GRAB: i32 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    Low,
    None,
    High,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    /// Corner opposite the pointer stays fixed.
    New {
        anchor: (i32, i32),
    },
    Move {
        grab: (i32, i32),
        start: Rect,
    },
    Resize {
        horizontal: Edge,
        vertical: Edge,
        start: Rect,
    },
}

pub struct Tool {
    /// Surface-local area the rectangle must stay inside.
    pub bounds: Rect,
    rect: Option<Rect>,
    drag: Option<Drag>,
}

impl Tool {
    pub fn new(bounds: Rect) -> Self {
        Self {
            bounds,
            rect: None,
            drag: None,
        }
    }

    pub fn rect(&self) -> Option<Rect> {
        self.rect
    }

    pub fn set(&mut self, rect: Rect) {
        self.rect = Some(self.clamp(rect));
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Below the minimum in either edge (or nothing drawn yet).
    pub fn too_small(&self) -> bool {
        self.rect
            .is_none_or(|rect| rect.width < MIN_SIZE || rect.height < MIN_SIZE)
    }

    fn clamp(&self, rect: Rect) -> Rect {
        let width = rect.width.clamp(1, self.bounds.width);
        let height = rect.height.clamp(1, self.bounds.height);
        let x = rect.x.clamp(self.bounds.x, self.bounds.right() - width);
        let y = rect.y.clamp(self.bounds.y, self.bounds.bottom() - height);

        Rect::new(x, y, width, height)
    }

    fn clamp_point(&self, x: i32, y: i32) -> (i32, i32) {
        (
            x.clamp(self.bounds.x, self.bounds.right()),
            y.clamp(self.bounds.y, self.bounds.bottom()),
        )
    }

    pub fn press(&mut self, x: i32, y: i32) {
        self.drag = Some(match self.rect.and_then(|rect| grab(rect, x, y)) {
            Some((horizontal, vertical)) if (horizontal, vertical) != (Edge::None, Edge::None) => {
                Drag::Resize {
                    horizontal,
                    vertical,
                    start: self.rect.unwrap_or_default(),
                }
            }
            Some(_) => Drag::Move {
                grab: (x, y),
                start: self.rect.unwrap_or_default(),
            },
            None => {
                self.rect = None;

                Drag::New {
                    anchor: self.clamp_point(x, y),
                }
            }
        });
    }

    pub fn motion(&mut self, x: i32, y: i32) {
        let Some(drag) = self.drag else {
            return;
        };

        let (px, py) = self.clamp_point(x, y);

        self.rect = Some(match drag {
            Drag::New { anchor } => corners(anchor, (px, py)),
            Drag::Move { grab, start } => self.clamp(start.offset(x - grab.0, y - grab.1)),
            Drag::Resize {
                horizontal,
                vertical,
                start,
            } => {
                let (left, right) = span(start.x, start.right(), horizontal, px);
                let (top, bottom) = span(start.y, start.bottom(), vertical, py);

                corners((left, top), (right, bottom))
            }
        });
    }

    pub fn release(&mut self) {
        self.drag = None;
    }

    /// Arrow key: moves by `delta`, or resizes the bottom-right corner when `resize`.
    pub fn nudge(&mut self, dx: i32, dy: i32, resize: bool) {
        let Some(rect) = self.rect else {
            return;
        };

        let moved = if resize {
            Rect::new(rect.x, rect.y, rect.width + dx, rect.height + dy)
        } else {
            rect.offset(dx, dy)
        };

        self.rect = Some(self.clamp(moved));
    }
}

fn corners(first: (i32, i32), second: (i32, i32)) -> Rect {
    Rect::new(
        first.0.min(second.0),
        first.1.min(second.1),
        (first.0 - second.0).abs(),
        (first.1 - second.1).abs(),
    )
}

/// New span of an axis whose `edge` follows the pointer at `at`.
fn span(low: i32, high: i32, edge: Edge, at: i32) -> (i32, i32) {
    match edge {
        Edge::Low => (at, high),
        Edge::High => (low, at),
        Edge::None => (low, high),
    }
}

/// Handle (edge pair) or interior under a point; `None` outside.
fn grab(rect: Rect, x: i32, y: i32) -> Option<(Edge, Edge)> {
    if !rect.inset(-GRAB).contains(x, y) {
        return None;
    }

    let axis = |at: i32, low: i32, high: i32| {
        if (at - low).abs() <= GRAB {
            Edge::Low
        } else if (at - high).abs() <= GRAB {
            Edge::High
        } else {
            Edge::None
        }
    };

    Some((
        axis(x, rect.x, rect.right()),
        axis(y, rect.y, rect.bottom()),
    ))
}

/// Writes `rgba` into every pixel of a cleared buffer outside `hole`.
pub fn scrim_outside(pixels: &mut [u32], width: i32, hole: Option<Rect>, rgba: Rgba) {
    let Color(color) = Color::from(rgba);
    let hole = hole.unwrap_or_default();

    for (row, line) in pixels.chunks_exact_mut(width as usize).enumerate() {
        let y = row as i32;

        for (column, pixel) in line.iter_mut().enumerate() {
            if !hole.contains(column as i32, y) {
                *pixel = color;
            }
        }
    }
}

const PILL: Style = Style::new(12, 600);

/// Rule-of-thirds guides while dragging.
const THIRDS: Rgba = Rgba::new(255, 255, 255, 0x55);

impl Painter<'_> {
    /// Border, thirds grid while dragging, handles and the size pill.
    pub fn region(&mut self, tool: &Tool, readout: &str) {
        let Some(rect) = tool.rect() else {
            return;
        };

        let theme = self.theme;

        let color = if tool.too_small() {
            theme.danger
        } else {
            theme.accent
        };

        for edge in [
            Rect::new(rect.x - 1, rect.y - 1, rect.width + 2, 2),
            Rect::new(rect.x - 1, rect.bottom() - 1, rect.width + 2, 2),
            Rect::new(rect.x - 1, rect.y - 1, 2, rect.height + 2),
            Rect::new(rect.right() - 1, rect.y - 1, 2, rect.height + 2),
        ] {
            self.ui.line(edge, color);
        }

        if tool.dragging() {
            for third in 1..3 {
                let x = rect.x + rect.width * third / 3;
                let y = rect.y + rect.height * third / 3;
                let grid = Rect::new(x, rect.y, 1, rect.height);

                self.ui.line(grid, THIRDS);
                self.ui.line(Rect::new(rect.x, y, rect.width, 1), THIRDS);
            }
        }

        for (px, py) in handles(rect) {
            let at = Rect::new(px - HANDLE / 2, py - HANDLE / 2, HANDLE, HANDLE);

            self.fill(at, 3, color);
        }

        self.size_pill(rect, readout, color);
    }

    /// Opaque pill above the rectangle, right-aligned; below when no room.
    fn size_pill(&mut self, rect: Rect, readout: &str, ink: Rgba) {
        let width = self.text.measure(readout, PILL) + 20;
        let height = 24;
        let above = rect.y - height - 8;
        let y = if above >= 0 { above } else { rect.bottom() + 8 };
        let pill = Rect::new(rect.right() - width, y, width, height);

        self.fill(
            pill,
            height / 2,
            Rgba {
                alpha: 255,
                ..self.theme.popover
            },
        );
        self.ring(pill, height / 2, 1, self.theme.border);
        self.label_centered(readout, PILL, pill, ink);
    }
}

fn handles(rect: Rect) -> [(i32, i32); 8] {
    let (cx, cy) = rect.center();

    [
        (rect.x, rect.y),
        (cx, rect.y),
        (rect.right(), rect.y),
        (rect.x, cy),
        (rect.right(), cy),
        (rect.x, rect.bottom()),
        (cx, rect.bottom()),
        (rect.right(), rect.bottom()),
    ]
}
