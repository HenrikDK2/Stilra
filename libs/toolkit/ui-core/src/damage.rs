//! Damage tracking: the changed parts of a surface as a short list of rectangles.

use crate::Rect;
use std::ops::Range;
use stilra_scale::Scale;

/// Rectangles kept apart before the least expensive merge.
const CAPACITY: usize = 8;

/// Changed regions of one surface, in logical pixels. Fixed capacity and no heap:
/// adding never allocates. Overlapping or touching rectangles merge; when the
/// list is full, the new rectangle merges with the entry it grows least.
///
/// ```text
/// use stilra_ui_core::{Damage, Rect};
///
/// let mut damage = Damage::default();
/// damage.add(Rect::new(0, 0, 10, 10));
/// damage.add(Rect::new(5, 5, 10, 10));
/// damage.add(Rect::new(40, 0, 4, 4));
/// assert_eq!(damage.rects(), [Rect::new(0, 0, 15, 15), Rect::new(40, 0, 4, 4)]);
///
/// damage.clear();
/// assert!(damage.is_empty());
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Damage {
    rects: [Rect; CAPACITY],
    len: usize,
}

impl Damage {
    /// Marks `rect` changed; empty rectangles are ignored.
    pub fn add(&mut self, rect: Rect) {
        if rect.is_empty() {
            return;
        }

        let mut merged = rect;

        // Absorb every entry the growing rectangle touches, so entries never overlap.
        let mut index = 0;

        while index < self.len {
            let entry = self.rects[index];

            if touches(entry, merged) {
                merged = merged.union(entry);
                self.remove(index);
                index = 0;
            } else {
                index += 1;
            }
        }

        if self.len < CAPACITY {
            self.rects[self.len] = merged;
            self.len += 1;
            return;
        }

        let cheapest = (0..self.len)
            .min_by_key(|&index| area(self.rects[index].union(merged)) - area(self.rects[index]))
            .unwrap_or(0);
        let combined = self.rects[cheapest].union(merged);

        self.remove(cheapest);
        self.add(combined);
    }

    /// The whole surface `width` x `height` changed.
    pub fn add_all(&mut self, width: i32, height: i32) {
        self.clear();
        self.add(Rect::new(0, 0, width, height));
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Changed rectangles; they never overlap.
    pub fn rects(&self) -> &[Rect] {
        &self.rects[..self.len]
    }

    /// Smallest rectangle covering every change.
    pub fn bounds(&self) -> Rect {
        self.rects()
            .iter()
            .fold(Rect::default(), |bounds, rect| bounds.union(*rect))
    }

    fn remove(&mut self, index: usize) {
        self.rects.copy_within(index + 1..self.len, index);
        self.len -= 1;
    }
}

fn touches(first: Rect, second: Rect) -> bool {
    first.x <= second.right()
        && second.x <= first.right()
        && first.y <= second.bottom()
        && second.y <= first.bottom()
}

fn area(rect: Rect) -> i64 {
    i64::from(rect.width) * i64::from(rect.height)
}

/// Index ranges of `rect`'s pixel rows in a buffer of `stride` pixels per row,
/// for a surface drawn at `scale`. `rect` must lie inside the surface.
///
/// ```text
/// use stilra_ui_core::{Rect, damage::pixel_rows};
///
/// let rows: Vec<_> = pixel_rows(Rect::new(1, 1, 2, 1), 2, 8).collect();
/// assert_eq!(rows, [18..22, 26..30]);
/// ```
pub fn pixel_rows(
    rect: Rect,
    scale: impl Into<Scale>,
    stride: usize,
) -> impl Iterator<Item = Range<usize>> {
    let physical = rect.scaled(scale);
    let top = physical.y.max(0) as usize;
    let bottom = physical.bottom().max(0) as usize;
    let left = physical.x.max(0) as usize;
    let width = physical.width.max(0) as usize;

    (top..bottom).map(move |row| {
        let start = row * stride + left;

        start..start + width
    })
}

#[test]
fn overflow_minimizes_extra_pixels() {
    let mut damage = Damage::default();
    damage.add(Rect::new(0, 0, 100, 1));
    damage.add(Rect::new(110, 0, 1, 1));
    for y in 1..=6 {
        damage.add(Rect::new(0, y * 50, 1, 1));
    }

    damage.add(Rect::new(101, 0, 1, 1));
    assert!(damage.rects().contains(&Rect::new(0, 0, 102, 1)));
}
