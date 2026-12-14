//! Bounded frame damage: the rectangles a frame has to repaint.
use crate::layout::Rect;

/// A window drawn with a decoration (focus handle) that grows past its tile.
pub trait Decorated {
    /// Damages the decoration of this window drawn at tile `tile`.
    fn damage_decoration(&self, tile: Rect, damage: &mut Damage);
}

/// Border strips of `tile`, `width` pixels wide; corners overlap.
pub fn edges(tile: Rect, width: i32) -> [Rect; 4] {
    [
        Rect::new(tile.x, tile.y, tile.w, width),
        Rect::new(tile.x, tile.y + tile.h - width, tile.w, width),
        Rect::new(tile.x, tile.y, width, tile.h),
        Rect::new(tile.x + tile.w - width, tile.y, width, tile.h),
    ]
}

/// Damage is a bounded set of at most `LIMIT` rectangles. Past the limit a new
/// rectangle merges into the stored one it wastes the least area on, so
/// fragmented damage grows slightly instead of fanning out into thousands of
/// row spans. A covering rectangle replaces the smaller rectangles it supersedes.
/// Grown damage repaints unchanged pixels identically.
pub struct Damage {
    rects: [Rect; LIMIT],
    len: usize,
    bounds: Rect,
    /// Lower bound on stored rectangle area; a merge may leave it conservative.
    area_floor: i64,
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
            area_floor: i64::MAX,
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
        self.area_floor = i64::MAX;
    }

    #[inline]
    pub fn add(&mut self, rect: Rect) {
        let rect = rect.clip(self.bounds);

        if rect.is_empty() || self.rects[..self.len].iter().any(|b| rect.clip(*b) == rect) {
            return;
        }

        stilra_sys::event::note_work();

        if rect == self.bounds {
            self.clear();
        } else if area(rect) > self.area_floor {
            self.remove_covered(rect);
        }

        self.area_floor = self.area_floor.min(area(rect));
        if self.len < LIMIT {
            self.rects[self.len] = rect;
            self.len += 1;
            return;
        }

        self.merge_cheapest(rect);
    }

    /// Equal or smaller rectangles cannot supersede existing coverage. Only
    /// larger adds scan again, retaining the order of the surviving rectangles.
    fn remove_covered(&mut self, cover: Rect) {
        let mut kept = 0;
        self.area_floor = i64::MAX;
        for index in 0..self.len {
            let rect = self.rects[index];
            if rect.clip(cover) != rect {
                self.rects[kept] = rect;
                kept += 1;
                self.area_floor = self.area_floor.min(area(rect));
            }
        }
        self.len = kept;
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

    /// Project each original rectangle once, retaining the usual clipping and
    /// containment rules. Each add writes at most one slot, always at or
    /// behind the input being consumed, even when the projection collapses.
    pub fn project(&mut self, mut project: impl FnMut(Rect) -> Rect) {
        let count = self.len;
        self.clear();
        for index in 0..count {
            let rect = project(self.rects[index]);
            self.add(rect);
        }
    }

    /// Add only the exposed portion of a previous placement.
    pub fn outside(&mut self, rect: Rect, cover: Rect) {
        for piece in rect.clip(self.bounds).subtract(cover) {
            self.add(piece);
        }
    }

    /// Damages what a move of `surface` from tile `old` to `new` uncovers: the old tile
    /// (only its part outside `new` without effects) and the focus handle of both, which
    /// grows above the tile and would otherwise leave stale strips behind.
    pub fn moved(&mut self, surface: &impl Decorated, old: Rect, new: Rect, effects: bool) {
        if effects {
            self.add(old);
        } else {
            self.outside(old, new);
        }

        for tile in [old, new] {
            surface.damage_decoration(tile, self);
        }
    }

    /// Damages `area`, where `surface` is drawn with tile `tile`, and the focus handle
    /// that grows above that tile: every change of where a window is drawn goes here.
    pub fn window(&mut self, surface: &impl Decorated, tile: Rect, area: Rect) {
        self.add(area);
        surface.damage_decoration(tile, self);
    }

    /// Damages the border strips of tile `rect`, `border_width` pixels wide.
    pub fn borders(&mut self, rect: Rect, border_width: i32) {
        for edge in edges(rect, border_width) {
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
    fn projection_keeps_unread_rectangles_when_earlier_ones_collapse() {
        let mut damage = Damage::new(64, 64);
        for x in [0, 4, 8, 12] {
            damage.add(Rect::new(x, 0, 2, 2));
        }
        let mut visited = Vec::new();
        damage.project(|r| {
            visited.push(r.x);
            Rect::new((r.x / 8) * 62, 0, 4, 2)
        });
        assert_eq!(visited, [0, 4, 8, 12]);
        assert_eq!(
            damage.iter().collect::<Vec<_>>(),
            [Rect::new(0, 0, 4, 2), Rect::new(62, 0, 2, 2)]
        );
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
