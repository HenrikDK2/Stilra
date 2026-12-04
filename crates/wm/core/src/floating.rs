use crate::layout::Rect;

#[derive(Clone, Copy, Default)]
pub struct Limits {
    pub min: (i32, i32),
    pub max: (i32, i32),
}

impl Limits {
    pub fn starts_floating(self, parent: bool, app: bool) -> bool {
        parent || app || self.fixed()
    }

    pub fn fixed(self) -> bool {
        self.min == self.max && self.min.0 > 0 && self.min.1 > 0
    }

    fn axis(value: i32, min: i32, max: i32) -> i32 {
        // Outer geometry includes two pixels of border on each side.
        let min = min.clamp(1, i32::MAX / 4).saturating_add(4);
        let max = if max == 0 {
            i32::MAX / 4 + 4
        } else {
            max.clamp(1, i32::MAX / 4) + 4
        };
        value.clamp(min, max.max(min))
    }

    pub fn centered(self, center: (i32, i32), image: (i32, i32)) -> Rect {
        let w = Self::axis(image.0 + 4, self.min.0, self.max.0);
        let h = Self::axis(image.1 + 4, self.min.1, self.max.1);
        Rect::new(center.0 - w / 2, center.1 - h / 2, w, h)
    }
}

#[derive(Clone, Copy)]
pub struct Grab {
    origin: (i32, i32),
    rect: Rect,
    pub left: bool,
    pub top: bool,
}

impl Grab {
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

    pub fn motion(self, point: (i32, i32), resize: bool, limits: Limits) -> Rect {
        let dx = point.0.saturating_sub(self.origin.0);
        let dy = point.1.saturating_sub(self.origin.1);
        let mut r = self.rect;
        if resize {
            r.w = Limits::axis(
                if self.left {
                    r.w.saturating_sub(dx)
                } else {
                    r.w.saturating_add(dx)
                },
                limits.min.0,
                limits.max.0,
            );
            r.h = Limits::axis(
                if self.top {
                    r.h.saturating_sub(dy)
                } else {
                    r.h.saturating_add(dy)
                },
                limits.min.1,
                limits.max.1,
            );
            if self.left {
                r.x += self.rect.w - r.w;
            }
            if self.top {
                r.y += self.rect.h - r.h;
            }
        } else {
            r.x = r.x.saturating_add(dx);
            r.y = r.y.saturating_add(dy);
        }
        r
    }
}

pub(crate) fn bounded(mut r: Rect, area: Rect) -> Rect {
    let (width, height) = (area.w, area.h);
    r.x -= area.x;
    r.y -= area.y;
    r.x =
        r.x.clamp(32.min(r.w).min(width) - r.w, width - 32.min(r.w).min(width));
    r.y = r.y.clamp(
        32.min(r.h).min(height) - r.h,
        height - 32.min(r.h).min(height),
    );
    r.x += area.x;
    r.y += area.y;
    r
}
