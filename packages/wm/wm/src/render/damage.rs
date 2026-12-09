use super::{Rect, edges};

/// Damage is a bounded set of at most `LIMIT` rectangles. Past the limit a new
/// rectangle merges into the stored one it wastes the least area on, so
/// fragmented damage grows slightly instead of fanning out into thousands of
/// row spans. Grown damage repaints unchanged pixels identically.
pub struct Damage {
    rects: [Rect; LIMIT],
    len: usize,
    bounds: Rect,
}

const LIMIT: usize = 64;

fn area(rect: Rect) -> i64 {
    i64::from(rect.w) * i64::from(rect.h)
}

impl Damage {
    pub fn new(w: i32, h: i32) -> Self {
        Self {
            rects: [Rect::default(); LIMIT],
            len: 0,
            bounds: Rect::new(0, 0, w, h),
        }
    }

    /// Damage covering the whole `w`x`h` area, for a first frame.
    pub fn full(w: i32, h: i32) -> Self {
        let mut damage = Self::new(w, h);
        damage.add(Rect::new(0, 0, w, h));

        damage
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn add(&mut self, r: Rect) {
        let r = r.clip(self.bounds);

        if r.w == 0 || r.h == 0 || self.rects[..self.len].iter().any(|b| r.clip(*b) == r) {
            return;
        }

        stilra_sys::event::note_work();

        if r == self.bounds {
            self.clear()
        }

        if self.len < LIMIT {
            self.rects[self.len] = r;
            self.len += 1;
            return;
        }

        self.merge_cheapest(r);
    }

    /// Grows the stored rectangle that wastes the least area to also cover
    /// `extra`: one O(LIMIT) scan per overflowing add.
    fn merge_cheapest(&mut self, extra: Rect) {
        let waste = |b: Rect| area(b.union(extra)) - area(b);
        let (index, _) = self.rects[..self.len]
            .iter()
            .enumerate()
            .min_by_key(|(_, b)| waste(**b))
            .expect("overflow implies a stored rectangle");

        self.rects[index] = self.rects[index].union(extra);
    }

    pub fn iter(&self) -> impl Iterator<Item = Rect> + '_ {
        self.rects[..self.len].iter().copied()
    }

    /// Rectangles that `iter` yields before index `index`.
    pub(super) fn previous(&self, index: usize) -> &[Rect] {
        &self.rects[..index.min(self.len)]
    }

    /// Add only the exposed portion of a previous placement.
    pub fn outside(&mut self, r: Rect, cover: Rect) {
        for piece in r.clip(self.bounds).subtract(cover) {
            self.add(piece);
        }
    }

    /// Damages what a move of `surface` from tile `old` to `new` uncovers: the old tile
    /// (only its part outside `new` without effects) and the focus handle of both, which
    /// grows above the tile and would otherwise leave stale strips behind.
    pub fn moved(&mut self, surface: &super::Surface, old: Rect, new: Rect, effects: bool) {
        if effects {
            self.add(old);
        } else {
            self.outside(old, new);
        }

        for tile in [old, new] {
            super::outline::Outline::for_surface(surface, tile).damage_mark(self, true);
        }
    }

    /// Damages `area`, where `surface` is drawn with tile `tile`, and the focus handle
    /// that grows above that tile: every change of where a window is drawn goes here.
    pub fn window(&mut self, surface: &super::Surface, tile: Rect, area: Rect) {
        self.add(area);
        super::outline::Outline::for_surface(surface, tile).damage_mark(self, true);
    }

    /// Damages the border strips of tile `r`, `border_width` pixels wide.
    pub fn borders(&mut self, r: Rect, border_width: i32) {
        for edge in edges(r, border_width) {
            self.add(edge)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn covered(damage: &Damage, x: i32, y: i32) -> bool {
        damage
            .iter()
            .any(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
    }

    #[test]
    fn many_small_rects_stay_bounded_and_covered() {
        let (w, h) = (5120, 1440);
        let rects: Vec<Rect> = (0..500)
            .map(|i| Rect::new((i * 97) % (w - 8), (i * 53) % (h - 4), 8, 4))
            .collect();
        let mut damage = Damage::new(w, h);
        let start = Instant::now();

        for r in &rects {
            damage.add(*r);
        }

        let elapsed = start.elapsed();

        assert!(damage.iter().count() <= LIMIT);
        assert!(elapsed.as_millis() < 50, "took {elapsed:?}");

        for r in &rects {
            for (x, y) in [(r.x, r.y), (r.x + r.w - 1, r.y + r.h - 1)] {
                assert!(covered(&damage, x, y), "({x},{y}) lost");
            }
        }
    }
}
