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
mod tests {
    use super::*;

    #[test]
    fn disjoint_cards_never_allocate_split_storage() {
        let mut cards = Region::default();
        for i in 0..51 {
            cards.add(Rect::new(i * 4, 0, 4, 8));
        }
        let mut remaining = Region::default();
        let mut scratch = Region::default();
        let result = cards.split(&mut remaining, &mut scratch);
        assert!(result == cards);
        assert_eq!((remaining.0.capacity(), scratch.0.capacity()), (0, 0));
        let allocation = result.0.as_ptr();
        let mut region = result;
        region.subtract(Rect::new(0, 8, 100, 1));
        assert_eq!(allocation, region.0.as_ptr());
    }

    #[test]
    fn split_keeps_piece_order_through_multiple_overlaps() {
        let mut region = Region::default();
        for x in [2, 6] {
            region.add(Rect::new(x, 0, 2, 10));
        }
        region.add(Rect::new(0, 0, 10, 10));
        let result = region.disjoint();
        let starts: Vec<_> = result.iter().map(|r| r.x).collect();
        assert_eq!(starts, [2, 6, 0, 4, 8]);
        assert!(result.iter().all(|r| r.w == 2));
    }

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
