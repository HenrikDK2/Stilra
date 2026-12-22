//! Floating window geometry: client size limits, drag anchors and keeping
//! windows reachable inside the usable area.

use crate::layout::Rect;

/// Largest accepted client size, leaving headroom for position arithmetic.
const MAX_CLIENT_SIZE: i32 = i32::MAX / 4;

/// Pixels of a floating window that stay inside the usable area.
const MIN_VISIBLE: i32 = 32;

/// Client size hints as `(width, height)`; zero means unset.
#[derive(Clone, Copy, Default)]
pub struct Limits {
    pub min: (i32, i32),
    pub max: (i32, i32),
}

impl Limits {
    pub fn starts_floating(self, parent: bool, app: bool) -> bool {
        parent || app || self.fixed()
    }

    /// True when the client asks for one exact non-zero size.
    pub fn fixed(self) -> bool {
        self.min == self.max && self.min.0 > 0 && self.min.1 > 0
    }

    /// Clamps an outer length (client plus borders) to the client limits.
    fn axis(value: i32, min: i32, max: i32, borders: i32) -> i32 {
        let min = min.clamp(1, MAX_CLIENT_SIZE).saturating_add(borders);

        let max = if max == 0 {
            MAX_CLIENT_SIZE + borders
        } else {
            max.clamp(1, MAX_CLIENT_SIZE) + borders
        };

        value.clamp(min, max.max(min))
    }

    /// Outer rectangle for a client `image` size, centered on `center`, with
    /// a `border` on each side.
    pub fn centered(self, center: (i32, i32), image: (i32, i32), border: i32) -> Rect {
        let borders = 2 * border;
        let w = Self::axis(
            image.0.saturating_add(borders),
            self.min.0,
            self.max.0,
            borders,
        );
        let h = Self::axis(
            image.1.saturating_add(borders),
            self.min.1,
            self.max.1,
            borders,
        );

        Rect::new(center.0 - w / 2, center.1 - h / 2, w, h)
    }
}

/// Pointer drag on a floating window.
///
/// `left` and `top` record which half the pointer grabbed; resizing moves
/// those edges and keeps the opposite ones fixed.
#[derive(Clone, Copy)]
pub struct Grab {
    /// Pointer position when the drag started or was last rebased.
    origin: (i32, i32),
    /// Window rectangle at `origin`.
    rect: Rect,
    pub left: bool,
    pub top: bool,
}

impl Grab {
    /// Starts a drag at pointer `origin` on window `rect`. The grabbed edges
    /// come from which half of `target` holds the pointer.
    pub fn new(origin: (i32, i32), target: Rect, rect: Rect) -> Self {
        Self {
            origin,
            rect,
            left: origin.0 < target.x + target.w / 2,
            top: origin.1 < target.y + target.h / 2,
        }
    }

    pub fn rebase(&mut self, point: (i32, i32), rect: Rect) {
        self.rect = rect;
        self.origin = point;
    }

    /// Window rectangle with the pointer at `point`: resized within `limits`
    /// when `resize` (with a `border` on each side), else moved.
    pub fn motion(self, point: (i32, i32), resize: bool, limits: Limits, border: i32) -> Rect {
        let dx = point.0.saturating_sub(self.origin.0);
        let dy = point.1.saturating_sub(self.origin.1);

        if resize {
            return self.resized(dx, dy, limits, 2 * border);
        }

        let mut moved = self.rect;
        moved.x = moved.x.saturating_add(dx);
        moved.y = moved.y.saturating_add(dy);

        moved
    }

    fn resized(self, dx: i32, dy: i32, limits: Limits, borders: i32) -> Rect {
        let mut resized = self.rect;
        resized.w = Limits::axis(
            dragged_length(resized.w, dx, self.left),
            limits.min.0,
            limits.max.0,
            borders,
        );
        resized.h = Limits::axis(
            dragged_length(resized.h, dy, self.top),
            limits.min.1,
            limits.max.1,
            borders,
        );

        // Grabbed left or top edges move; the opposite edges stay put.
        if self.left {
            resized.x += self.rect.w - resized.w;
        }

        if self.top {
            resized.y += self.rect.h - resized.h;
        }

        resized
    }
}

/// Length after dragging the start edge (`from_start`) or end edge by `delta`.
fn dragged_length(length: i32, delta: i32, from_start: bool) -> i32 {
    if from_start {
        length.saturating_sub(delta)
    } else {
        length.saturating_add(delta)
    }
}

/// Moves `rect` so at least `MIN_VISIBLE` pixels per axis stay inside `area`
/// (less when the window or area is smaller).
pub(crate) fn bounded(mut rect: Rect, area: Rect) -> Rect {
    rect.x = area.x + keep_visible(rect.x - area.x, rect.w, area.w);
    rect.y = area.y + keep_visible(rect.y - area.y, rect.h, area.h);

    rect
}

/// Keeps the top left of a window centered at `rect` inside `area`: a window larger than the
/// area would hide its title bar. A window already past that edge at `from` stays there.
pub fn keep_corner(mut rect: Rect, from: Rect, area: Rect) -> Rect {
    rect.x = rect.x.max(area.x.min(from.x));
    rect.y = rect.y.max(area.y.min(from.y));

    rect
}

/// Clamps an offset within `available` so part of `length` stays visible.
fn keep_visible(offset: i32, length: i32, available: i32) -> i32 {
    let visible = MIN_VISIBLE.min(length).min(available);
    offset.clamp(visible - length, available - visible)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_larger_than_the_area_keeps_its_corner_in_view() {
        let area = Rect::new(100, 40, 800, 600);
        let center = (500, 340);
        let kept =
            |w, h, from| keep_corner(Limits::default().centered(center, (w, h), 0), from, area);
        assert_eq!(kept(400, 300, area), Rect::new(300, 190, 400, 300));
        assert_eq!(kept(400, 1000, area), Rect::new(300, 40, 400, 1000));
        assert_eq!(kept(1000, 300, area), Rect::new(100, 190, 1000, 300));
        // Dragged partly above the area by hand: a new size does not pull it back.
        let above = Rect::new(300, -200, 400, 300);
        assert_eq!(kept(400, 1000, above), Rect::new(300, -160, 400, 1000));
    }

    #[test]
    fn native_maximum_integer_size_is_bounded_before_adding_borders() {
        let request = (i32::MAX, i32::MAX);
        let limits = Limits {
            min: request,
            max: request,
        };
        for size in [limits, Limits::default()] {
            let rect = size.centered((400, 300), request, 2);
            assert_eq!(rect.w, MAX_CLIENT_SIZE + 4);
            assert_eq!(rect.h, MAX_CLIENT_SIZE + 4);
            assert_eq!((rect.x + rect.w / 2, rect.y + rect.h / 2), (400, 300));
        }
    }
}
