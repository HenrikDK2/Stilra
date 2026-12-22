use crate::Rect;

/// A rectangle list that preserves insertion order and supports coverage operations.
///
/// ```text
/// use stilra_scale::{Rect, Region};
///
/// let mut region = Region::default();
/// region.add(Rect::new(0, 0, 10, 10));
/// region.subtract(Rect::new(0, 0, 5, 10));
/// assert_eq!(region.iter().next(), Some(Rect::new(5, 0, 5, 10)));
/// ```
#[derive(Default, Clone, PartialEq, Eq)]
pub struct Region(Vec<Rect>);

/// Most rectangles one region keeps. Client regions beyond this lose the
/// excess, which only shrinks them, and it bounds `cache_coverage`.
pub const MAX_RECTS: usize = 256;

impl Region {
    pub fn add(&mut self, rect: Rect) {
        if rect.w > 0 && rect.h > 0 && self.0.len() < MAX_RECTS {
            self.0.push(rect);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = Rect> + '_ {
        self.0.iter().copied()
    }

    /// The same area as non-overlapping rectangles, so a surface drawn
    /// through them blends once per pixel. Falls back to the bounding box
    /// if splitting would exceed `MAX_RECTS`.
    pub fn disjoint(&self) -> Self {
        self.split(&mut Self::default(), &mut Self::default())
    }

    fn split(&self, remaining: &mut Self, scratch: &mut Self) -> Self {
        let mut result = Self(Vec::with_capacity(self.len()));
        for &rect in &self.0 {
            let Some(start) = result.0.iter().position(|&r| !r.clip(rect).is_empty()) else {
                if result.len() == MAX_RECTS {
                    return self.bounding_box();
                }
                result.add(rect);
                continue;
            };
            remaining.0.clear();
            remaining.add(rect);
            for &placed in &result.0[start..] {
                if !remaining.subtract_into(placed, scratch) {
                    return self.bounding_box();
                }
                if remaining.is_empty() {
                    break;
                }
            }
            if result.len() + remaining.len() > MAX_RECTS {
                return self.bounding_box();
            }
            result.0.append(&mut remaining.0);
        }
        result
    }

    fn bounding_box(&self) -> Self {
        let mut iter = self.0.iter().copied();
        let Some(first) = iter.next() else {
            return Self::default();
        };
        let (mut min_x, mut min_y) = (first.x, first.y);
        let (mut max_x, mut max_y) = (
            first.x.saturating_add(first.w),
            first.y.saturating_add(first.h),
        );

        for rect in iter {
            min_x = min_x.min(rect.x);
            min_y = min_y.min(rect.y);
            max_x = max_x.max(rect.x.saturating_add(rect.w));
            max_y = max_y.max(rect.y.saturating_add(rect.h));
        }

        let mut bounds = Self::default();
        bounds.add(Rect::new(
            min_x,
            min_y,
            max_x.saturating_sub(min_x),
            max_y.saturating_sub(min_y),
        ));
        bounds
    }

    pub fn subtract(&mut self, cut: Rect) {
        self.subtract_into(cut, &mut Self::default());
    }

    // Return false when the cap truncates a split. Public subtraction keeps
    // the bounded prefix, whereas blend masks need the bounding-box fallback.
    fn subtract_into(&mut self, cut: Rect, scratch: &mut Self) -> bool {
        if !self.0.iter().any(|r| !r.clip(cut).is_empty()) {
            return true;
        }
        scratch.0.clear();
        std::mem::swap(self, scratch);
        for &rect in &scratch.0 {
            for piece in rect.subtract(cut) {
                if self.len() == MAX_RECTS {
                    return false;
                }
                self.add(piece);
            }
        }
        true
    }

    /// Cache output coverage on the opaque-region snapshot, outside the paint path.
    pub fn cache_coverage(&mut self, bounds: Rect) {
        if bounds.w <= 0 || bounds.h <= 0 || self.covers(bounds) {
            return;
        }

        let (Some(right), Some(bottom)) = (
            bounds.x.checked_add(bounds.w),
            bounds.y.checked_add(bounds.h),
        ) else {
            return;
        };
        let mut y = bounds.y;

        while y < bottom {
            let mut next_y = bottom;
            let mut x = bounds.x;

            while x < right {
                let mut next_x = x;

                for r in &self.0 {
                    let end_y = r.y.saturating_add(r.h);

                    if r.y <= y && y < end_y && r.x <= x && x < r.x.saturating_add(r.w) {
                        next_x = next_x.max(r.x.saturating_add(r.w));
                        next_y = next_y.min(end_y);
                    }
                }

                if next_x == x {
                    return;
                }

                x = next_x;
            }

            // Every interval used above remains covered through this band.
            y = next_y;
        }

        self.0.push(bounds);
    }

    pub fn covers(&self, bounds: Rect) -> bool {
        self.0.iter().any(|rect| rect.clip(bounds) == bounds)
    }
}

#[cfg(test)]
mod tests;
