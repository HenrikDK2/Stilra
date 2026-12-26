//! Bounded frame damage: the rectangles a frame has to repaint.
use crate::layout::Rect;
mod rows;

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
/// rectangle merges with an old one or displaces a cheaper pair, so
/// fragmented damage grows slightly instead of fanning out into thousands of
/// row spans. A covering rectangle replaces the smaller rectangles it supersedes.
/// Grown damage repaints unchanged pixels identically.
pub struct Damage {
    rects: [Rect; LIMIT],
    len: usize,
    bounds: Rect,
    /// Lower bound on stored rectangle area; a merge may leave it conservative.
    area_floor: i64,
    /// Damage added beside `bounds`, for the other monitors of the desktop.
    beside: Option<Box<Damage>>,
    /// The scene changed, not only what is drawn over it ([`Self::add_over`]).
    scene: bool,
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
            beside: None,
            scene: false,
        }
    }

    /// Damage of the monitor that shows `area` of a `w`x`h` desktop. What is added beside
    /// it is kept for [`Self::take_beside`].
    pub fn of_monitor(area: Rect, (w, h): (i32, i32)) -> Self {
        Self {
            bounds: area,
            beside: Some(Box::new(Self::new(w, h))),
            ..Self::new(w, h)
        }
    }

    /// Moves the damage beside this monitor into `desktop`.
    pub fn take_beside(&mut self, desktop: &mut Self) {
        let Some(beside) = &mut self.beside else {
            return;
        };

        desktop.add_all(beside, desktop.bounds);
        beside.clear();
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

    /// Damages the whole area.
    pub fn fill(&mut self) {
        self.add(self.bounds);
    }

    pub fn clear(&mut self) {
        self.remove_all();
        self.scene = false;
    }

    fn remove_all(&mut self) {
        self.len = 0;
        self.area_floor = i64::MAX;
    }

    /// Whether the scene changed, not only what is drawn over it.
    pub fn changes_scene(&self) -> bool {
        self.scene
    }

    #[inline]
    pub fn add(&mut self, rect: Rect) {
        self.insert(rect, true);
    }

    /// Damages `rect` for something drawn over the scene, which is as it was.
    pub fn add_over(&mut self, rect: Rect) {
        self.insert(rect, false);
    }

    /// Adds what `other` has inside `area`.
    pub fn add_all(&mut self, other: &Self, area: Rect) {
        for rect in other.iter() {
            self.insert(rect.clip(area), other.scene);
        }
    }

    fn insert(&mut self, rect: Rect, scene: bool) {
        if let Some(beside) = &mut self.beside {
            for piece in rect.subtract(self.bounds) {
                beside.insert(piece, scene);
            }
        }

        let rect = rect.clip(self.bounds);

        if rect.is_empty() {
            return;
        }

        // Covered damage draws nothing more, but it can be the first news of the scene.
        self.scene |= scene;

        if self.rects[..self.len].iter().any(|b| rect.clip(*b) == rect) {
            return;
        }

        stilra_sys::event::note_work();

        if rect == self.bounds {
            self.remove_all();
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

    /// Compare the cheapest insertion with neighboring old pairs only if
    /// insertion would waste more than the incoming area. Remains O(LIMIT).
    fn merge_cheapest(&mut self, extra: Rect) {
        let waste = |b: Rect| area(b.union(extra)) - area(b);
        let (index, _) = self.rects[..self.len]
            .iter()
            .enumerate()
            .min_by_key(|(_, b)| waste(**b))
            .expect("overflow implies a stored rectangle");

        let mut cost = waste(self.rects[index]) - area(extra);
        // opt-switch: owner=wm since=2026-12-20
        if cost > area(extra) && stilra_sys::opt!("damage-neighbors") {
            let mut pair = None;
            for (i, &[a, b]) in self.rects.array_windows::<2>().enumerate() {
                let growth = area(a.union(b)) - area(a) - area(b);
                if growth < cost {
                    pair = Some(i);
                    cost = growth;
                }
            }
            if let Some(i) = pair {
                stilra_sys::opt_active!("damage-neighbors");
                self.rects[i] = self.rects[i].union(self.rects[i + 1]);
                self.rects[i + 1] = extra;
                return;
            }
        }
        self.rects[index] = self.rects[index].union(extra);
    }

    pub fn iter(&self) -> impl Iterator<Item = Rect> + Clone + '_ {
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
mod monitor_tests;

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
    fn distant_overflow_can_merge_old_neighbors_instead() {
        let mut damage = Damage::new(3840, 2160);
        for i in 0..64 {
            damage.add(Rect::new(32 * i, 0, 16, 16));
        }
        damage.add(Rect::new(3824, 2144, 16, 16));
        let pixels = damage.iter().map(area).sum::<i64>();
        assert_eq!(
            pixels,
            if stilra_sys::opt!("damage-neighbors") {
                16_896
            } else {
                3_955_968
            }
        );
        assert!(covered(&damage, 3839, 2159));
        for i in 0..64 {
            assert!(covered(&damage, 32 * i + 15, 15));
        }
    }

    #[test]
    fn clipped_overflow_covers_every_changed_pixel_in_either_order() {
        for reverse in [true, false] {
            let mut damage = Damage::new(97, 63);
            let mut exact = [[false; 97]; 63];
            for i in 0..240 {
                let n = if reverse { 239 - i } else { i };
                let r = Rect::new((n * 73) % 103 - 3, (n * 11) % 71 - 5, n % 6 + 1, n % 5 + 1);
                damage.add(r);
                let clipped = r.clip(damage.bounds);
                for y in clipped.y..clipped.y + clipped.h {
                    for x in clipped.x..clipped.x + clipped.w {
                        exact[y as usize][x as usize] = true;
                    }
                }
            }
            assert!(damage.iter().count() <= LIMIT);
            assert!(damage.iter().all(|r| r.clip(damage.bounds) == r));
            for (y, row) in exact.iter().enumerate() {
                for (x, changed) in row.iter().enumerate() {
                    assert!(!changed || covered(&damage, x as i32, y as i32));
                }
            }
        }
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
