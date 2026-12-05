use crate::Rect;

/// A rectangle list that preserves insertion order and supports coverage operations.
///
/// ```
/// use stilra_scale::{Rect, Region};
///
/// let mut region = Region::default();
/// region.add(Rect::new(0, 0, 10, 10));
/// region.subtract(Rect::new(0, 0, 5, 10));
/// assert_eq!(region.iter().next(), Some(Rect::new(5, 0, 5, 10)));
/// ```
#[derive(Default, Clone, PartialEq, Eq)]
pub struct Region(Vec<Rect>);

impl Region {
    pub fn add(&mut self, rect: Rect) {
        if rect.w > 0 && rect.h > 0 {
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
    /// through them blends once per pixel.
    pub fn disjoint(&self) -> Self {
        let mut result = Self::default();

        for rect in &self.0 {
            let mut remaining = Self::default();
            remaining.add(*rect);

            for placed in &result.0 {
                remaining.subtract(*placed);
            }

            result.0.extend(remaining.0);
        }

        result
    }

    pub fn subtract(&mut self, cut: Rect) {
        let old = std::mem::take(&mut self.0);

        for rect in old {
            for piece in rect.subtract(cut) {
                self.0.push(piece);
            }
        }
    }

    /// Cache output coverage on the opaque-region snapshot, outside the paint path.
    pub fn cache_coverage(&mut self, bounds: Rect) {
        if self.covers(bounds) {
            return;
        }

        let right = bounds.x + bounds.w;
        let bottom = bounds.y + bounds.h;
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

        self.add(bounds);
    }

    pub fn covers(&self, bounds: Rect) -> bool {
        self.0.iter().any(|rect| rect.clip(bounds) == bounds)
    }
}
