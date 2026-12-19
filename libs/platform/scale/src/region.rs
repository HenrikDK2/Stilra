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
        let mut result = Self::default();

        for rect in &self.0 {
            let mut remaining = Self::default();
            remaining.add(*rect);

            for placed in &result.0 {
                remaining.subtract(*placed);
                if remaining.is_empty() {
                    break;
                }
            }

            if result.0.len() + remaining.0.len() > MAX_RECTS {
                return self.bounding_box();
            }

            result.0.extend(remaining.0);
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
        let old = std::mem::take(&mut self.0);

        for rect in old {
            for piece in rect.subtract(cut) {
                self.add(piece);
            }
        }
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
mod tests {
    use super::*;

    #[test]
    fn rect_count_is_capped() {
        let mut region = Region::default();

        for x in 0..100_000 {
            region.add(Rect::new(x, 0, 1, 1));
        }

        assert!(region.len() <= MAX_RECTS);

        for x in 0..1000 {
            region.subtract(Rect::new(x, 0, 1, 1));
        }

        assert!(region.len() <= MAX_RECTS);
    }

    #[test]
    fn many_tile_coverage_is_bounded() {
        let mut region = Region::default();

        for x in 0..2000 {
            for y in 0..50 {
                region.add(Rect::new(x, y, 1, 1));
            }
        }

        let start = std::time::Instant::now();
        region.cache_coverage(Rect::new(0, 0, 2000, 50));
        assert!(start.elapsed() < std::time::Duration::from_millis(100));
    }

    #[test]
    fn disjoint_overlapping_grid_stays_bounded() {
        let mut region = Region::default();

        for i in 0..128 {
            region.add(Rect::new(i * 2, 0, 1, 256));
            region.add(Rect::new(0, i * 2, 256, 1));
        }

        let start = std::time::Instant::now();
        let disjoint = region.disjoint();
        assert!(disjoint.len() <= MAX_RECTS);
        assert!(start.elapsed() < std::time::Duration::from_millis(100));
    }

    #[test]
    fn cache_coverage_ignores_empty_and_overflowing_bounds() {
        let mut region = Region::default();
        region.cache_coverage(Rect::new(0, 0, 0, 10));
        region.cache_coverage(Rect::new(0, 0, 10, -1));
        region.cache_coverage(Rect::new(i32::MAX, 0, 10, 10));
        assert!(region.is_empty());
    }
}
