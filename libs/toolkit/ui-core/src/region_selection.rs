use crate::{
    Rect,
    interact::{PointerHit, ResizeCursor},
};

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

/// Bounded drag, resize and keyboard nudge selection.
///
/// ```text
/// use stilra_ui_core::{Rect, RegionSelection};
/// let mut selection = RegionSelection::new(Rect::new(0, 0, 320, 200));
/// selection.press(10, 20);
/// selection.motion(70, 80);
/// selection.release();
/// assert_eq!(selection.rect(), Some(Rect::new(10, 20, 60, 60)));
/// ```
pub struct RegionSelection {
    /// Surface-local area the rectangle must stay inside.
    bounds: Rect,
    rect: Option<Rect>,
    drag: Option<Drag>,
}

impl RegionSelection {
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
        self.rect = (!self.bounds.is_empty()).then(|| self.clamp(rect));
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Whether pressing this point would grab a resize edge instead of moving the region.
    pub fn resize_hit(&self, x: i32, y: i32) -> bool {
        self.rect
            .and_then(|rect| grab(rect, x, y))
            .is_some_and(|edges| edges != (Edge::None, Edge::None))
    }

    /// Hit the same handles used by a drag, retaining their cursor while grabbed.
    pub fn pointer_hit<K>(&self, x: i32, y: i32) -> PointerHit<K> {
        let edges = match self.drag {
            Some(Drag::Move { .. }) => return PointerHit::Grabbing,
            Some(Drag::New { .. }) => return PointerHit::Crosshair,
            Some(Drag::Resize {
                horizontal,
                vertical,
                ..
            }) => Some((horizontal, vertical)),
            None => self.rect.and_then(|rect| grab(rect, x, y)),
        };

        match edges {
            None => PointerHit::Crosshair,
            Some((Edge::None, Edge::None)) => PointerHit::Drag,
            Some((_, Edge::None)) => PointerHit::Resize(ResizeCursor::Horizontal),
            Some((Edge::None, _)) => PointerHit::Resize(ResizeCursor::Vertical),
            Some((horizontal, vertical)) if horizontal == vertical => {
                PointerHit::Resize(ResizeCursor::DownRight)
            }
            Some(_) => PointerHit::Resize(ResizeCursor::DownLeft),
        }
    }

    /// Below the minimum in either edge (or nothing drawn yet).
    pub fn too_small(&self, minimum: i32) -> bool {
        self.rect
            .is_none_or(|rect| rect.width < minimum || rect.height < minimum)
    }

    fn clamp(&self, rect: Rect) -> Rect {
        let max_width = self.bounds.width.max(1);
        let max_height = self.bounds.height.max(1);
        let width = rect.width.clamp(1, max_width);
        let height = rect.height.clamp(1, max_height);
        let max_x = self.bounds.right().saturating_sub(width).max(self.bounds.x);
        let max_y = self
            .bounds
            .bottom()
            .saturating_sub(height)
            .max(self.bounds.y);
        let x = rect.x.clamp(self.bounds.x, max_x);
        let y = rect.y.clamp(self.bounds.y, max_y);

        Rect::new(x, y, width, height)
    }

    fn clamp_point(&self, x: i32, y: i32) -> (i32, i32) {
        (
            x.clamp(self.bounds.x, self.bounds.right().max(self.bounds.x)),
            y.clamp(self.bounds.y, self.bounds.bottom().max(self.bounds.y)),
        )
    }

    pub fn press(&mut self, x: i32, y: i32) {
        if self.bounds.is_empty() {
            return;
        }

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

        if self.bounds.is_empty() {
            return;
        }

        let moved = if resize {
            let max_width = self.bounds.right().saturating_sub(rect.x).max(1);
            let max_height = self.bounds.bottom().saturating_sub(rect.y).max(1);
            Rect::new(
                rect.x,
                rect.y,
                rect.width.saturating_add(dx).clamp(1, max_width),
                rect.height.saturating_add(dy).clamp(1, max_height),
            )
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
        // Narrow selections have overlapping handles. Prefer the closer edge,
        // keeping the low edge on an exact tie.
        let near_low = (at - low).abs();
        let near_high = (at - high).abs();
        if near_low <= GRAB && near_low <= near_high {
            Edge::Low
        } else if near_high <= GRAB {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_resize_handles_keep_the_opposite_corner_fixed() {
        let bounds = Rect::new(0, 0, 640, 480);
        for size in 1..=GRAB {
            for (x, y, left, top) in [
                (0, 0, 80, 80),
                (size, 0, 100, 80),
                (0, size, 80, 100),
                (size, size, 100, 100),
            ] {
                let mut region = RegionSelection::new(bounds);
                region.press(100, 100);
                region.motion(100 + size, 100 + size);
                region.release();

                region.press(100 + x, 100 + y);
                region.motion(left + x * 2, top + y * 2);
                region.release();

                let rect = region.rect().unwrap();
                assert_eq!((rect.x, rect.y), (left, top));
                assert_eq!(rect.right(), 100 + size + x);
                assert_eq!(rect.bottom(), 100 + size + y);
            }
        }
    }

    #[test]
    fn nudge_does_not_panic_when_bounds_shrink_or_empty() {
        let mut region = RegionSelection::new(Rect::new(0, 0, 200, 200));
        region.set(Rect::new(150, 150, 40, 40));
        region.bounds = Rect::new(0, 0, 100, 100);
        region.nudge(10, 10, true);
        let rect = region.rect().unwrap();
        assert!(rect.width >= 1 && rect.height >= 1);

        region.bounds = Rect::new(0, 0, 0, 0);
        region.nudge(5, 5, true);
    }
}
