use wm_core::layout::Rect;

/// Most damage rectangles reported per frame; more collapse into one bounding box.
pub(crate) const MAX_RECTS: usize = 16;

/// Damage accumulated for one capture buffer since its last write.
///
/// Fixed capacity, so accumulating never allocates. Overflow collapses every
/// rectangle into their bounding box.
#[derive(Clone, Copy, Default)]
pub(crate) struct FrameDamage {
    rects: [Rect; MAX_RECTS],
    len: usize,
}

impl FrameDamage {
    pub(crate) fn full(bounds: Rect) -> Self {
        let mut damage = Self::default();
        damage.add(bounds);

        damage
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn clear(&mut self) {
        self.len = 0;
    }

    pub(crate) fn rects(&self) -> &[Rect] {
        &self.rects[..self.len]
    }

    pub(crate) fn add(&mut self, rect: Rect) {
        if rect.w <= 0 || rect.h <= 0 {
            return;
        }

        if self.rects().iter().any(|held| contains(*held, rect)) {
            return;
        }

        // Drop held rectangles the new one covers before taking a slot.
        let mut kept = 0;

        for index in 0..self.len {
            let held = self.rects[index];

            if !contains(rect, held) {
                self.rects[kept] = held;
                kept += 1;
            }
        }

        self.len = kept;

        if self.len == MAX_RECTS {
            let bounds = self
                .rects()
                .iter()
                .fold(rect, |all, held| union(all, *held));
            self.rects[0] = bounds;
            self.len = 1;
            return;
        }

        self.rects[self.len] = rect;
        self.len += 1;
    }

    /// The part of this damage inside `area`.
    pub(crate) fn within(&self, area: Rect) -> Self {
        let mut inside = Self::default();

        for rect in self.rects() {
            inside.add(rect.clip(area));
        }

        inside
    }

    /// Add `other`'s rectangles, clipped to `bounds`.
    pub(crate) fn merge(&mut self, other: &Self, bounds: Rect) {
        for rect in other.rects() {
            self.add(rect.clip(bounds));
        }
    }
}

fn contains(outer: Rect, inner: Rect) -> bool {
    outer.clip(inner) == inner
}

fn union(first: Rect, second: Rect) -> Rect {
    let x = first.x.min(second.x);
    let y = first.y.min(second.y);
    let right = (first.x + first.w).max(second.x + second.w);
    let bottom = (first.y + first.h).max(second.y + second.h);

    Rect::new(x, y, right - x, bottom - y)
}
