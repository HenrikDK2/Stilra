//! Remaining-time bars repainted on their own between full paints.
//!
//! A full paint draws the cards without bars, keeps the physical pixels under
//! each bar, then draws the bars. A bar frame puts those pixels back and draws
//! only the bars, so the toast's text, buttons and blur are not repainted and
//! the commit damages only the bar rows.

use crate::toast::Stack;
use stilra_ui::{Rect, Scale};

pub struct Bars {
    /// Physical rectangle and the pixels under it, per bar.
    backdrops: Vec<(Rect, Vec<u32>)>,
    /// Logical rectangle of each captured bar, kept separate so stacked bars do not
    /// collapse into a single bounding box covering the cards between them.
    areas: Vec<Rect>,
    /// Canvas stride and length at capture.
    size: (usize, usize),
    /// The canvas needs a full paint before bars can be repainted alone.
    full: bool,
    /// Bar fills on the canvas, to skip frames where no bar moves a pixel.
    fills: Vec<Rect>,
}

impl Default for Bars {
    fn default() -> Self {
        Self {
            backdrops: Vec::new(),
            areas: Vec::new(),
            size: (0, 0),
            full: true,
            fills: Vec::new(),
        }
    }
}

impl Bars {
    pub fn full(&self) -> bool {
        self.full
    }

    /// Something besides the bars changed: the next paint is a full one.
    pub fn invalidate(&mut self) {
        self.full = true;
    }

    /// A frame with these bar `fills` reached a buffer.
    pub fn painted(&mut self, fills: Vec<Rect>) {
        self.full = false;
        self.fills = fills;
    }

    /// Keep the pixels under every bar of `stack`, painted without bars.
    pub fn capture(&mut self, stack: &Stack, pixels: &[u32], stride: usize, scale: Scale) {
        let rows = pixels.len() / stride.max(1);
        let canvas = Rect::new(0, 0, stride as i32, rows as i32);
        self.size = (stride, pixels.len());
        let mut spare = std::mem::take(&mut self.backdrops);
        self.areas.clear();

        for area in stack.timers() {
            // One spare physical pixel around the bar covers anti-aliased edges.
            let rect = grow(area.scaled(scale)).intersection(canvas);

            if rect.is_empty() {
                continue;
            }

            let mut saved = spare.pop().map(|(_, saved)| saved).unwrap_or_default();
            saved.clear();
            for range in rows_of(rect, stride) {
                saved.extend_from_slice(&pixels[range]);
            }

            self.backdrops.push((rect, saved));
            self.areas.push(area);
        }
    }

    /// Logical damage rectangles for a bar-only step to `fills`.
    /// Returns `None` when a full paint is required or no bars were captured, and an empty
    /// iterator when no bar changed since the last painted frame.
    pub fn damage<'a>(&'a self, fills: &'a [Rect]) -> Option<impl Iterator<Item = Rect> + 'a> {
        if self.full || self.areas.is_empty() {
            return None;
        }

        let unchanged = self.fills == fills;
        let aligned = !unchanged
            && self.areas.len() == fills.len()
            && self.fills.len() == fills.len()
            && self
                .areas
                .iter()
                .zip(fills)
                .all(|(area, fill)| area.x == fill.x && area.y == fill.y);

        Some(
            self.areas
                .iter()
                .enumerate()
                .filter(move |&(index, _)| {
                    !unchanged && (!aligned || self.fills[index] != fills[index])
                })
                .map(|(_, &area)| grow(area)),
        )
    }

    /// Put back the pixels under every bar before the bars are drawn again.
    pub fn restore(&self, pixels: &mut [u32], stride: usize) -> bool {
        // A resized or rescaled canvas needs a full paint first.
        if (stride, pixels.len()) != self.size {
            return false;
        }

        for (rect, saved) in &self.backdrops {
            let width = rect.width as usize;

            for (row, range) in rows_of(*rect, stride).enumerate() {
                pixels[range].copy_from_slice(&saved[row * width..(row + 1) * width]);
            }
        }

        true
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

fn grow(rect: Rect) -> Rect {
    Rect::new(rect.x - 1, rect.y - 1, rect.width + 2, rect.height + 2)
}

fn rows_of(rect: Rect, stride: usize) -> impl Iterator<Item = std::ops::Range<usize>> {
    let (x, width) = (rect.x as usize, rect.width as usize);

    (rect.y as usize..rect.bottom() as usize).map(move |y| y * stride + x..y * stride + x + width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toast::Card;

    fn stacked_timers(ys: &[i32]) -> Stack {
        let cards = ys
            .iter()
            .enumerate()
            .map(|(index, &y)| Card {
                id: index as u32 + 1,
                area: Rect::new(0, y, 360, 100),
                content: Rect::new(12, y + 12, 336, 76),
                title: Vec::new(),
                body: Vec::new(),
                reply: None,
                progress: None,
                more: None,
                alpha: 255,
                timer: Some(Rect::new(12, y + 1, 336, 2)),
            })
            .collect();

        Stack {
            cards,
            targets: Vec::new(),
            width: 360,
            height: ys.last().map_or(0, |&y| y + 100),
        }
    }

    fn area_px(rect: Rect) -> i64 {
        i64::from(rect.width) * i64::from(rect.height)
    }

    #[test]
    fn stacked_bars_emit_separate_rects_well_below_union_area() {
        let stack = stacked_timers(&[0, 108, 216]);
        let stride = stack.width as usize;
        let pixels = vec![0u32; stride * stack.height as usize];
        let mut bars = Bars::default();
        bars.capture(&stack, &pixels, stride, Scale::ONE);

        let initial: Vec<_> = stack.timers().collect();
        bars.painted(initial.clone());
        let stepped: Vec<_> = initial
            .iter()
            .map(|rect| Rect::new(rect.x, rect.y, rect.width - 4, rect.height))
            .collect();

        let rects: Vec<_> = bars.damage(&stepped).expect("bar-only damage").collect();
        assert_eq!(rects, initial.iter().copied().map(grow).collect::<Vec<_>>());

        let total: i64 = rects.iter().copied().map(area_px).sum();
        let union = rects
            .iter()
            .copied()
            .reduce(Rect::union)
            .expect("non-empty damage");
        assert!(
            total * 10 < area_px(union),
            "per-bar area {total} should be a small fraction of union {}",
            area_px(union)
        );
    }

    #[test]
    fn unchanged_bars_are_omitted_and_full_paint_returns_none() {
        let stack = stacked_timers(&[0, 108, 216]);
        let stride = stack.width as usize;
        let pixels = vec![0u32; stride * stack.height as usize];
        let mut bars = Bars::default();
        bars.capture(&stack, &pixels, stride, Scale::ONE);

        let initial: Vec<_> = stack.timers().collect();
        assert!(bars.damage(&initial).is_none(), "full paint still due");

        bars.painted(initial.clone());
        assert_eq!(bars.damage(&initial).unwrap().count(), 0);

        let mut middle_only = initial.clone();
        middle_only[1].width -= 3;
        let rects: Vec<_> = bars.damage(&middle_only).unwrap().collect();
        assert_eq!(rects, [grow(initial[1])]);

        // Shrinking a bar all the way to width 0 still damages its full bar track once.
        let mut drained = middle_only.clone();
        drained[1].width = 0;
        bars.painted(middle_only);
        assert_eq!(
            bars.damage(&drained).unwrap().collect::<Vec<_>>(),
            [grow(initial[1])]
        );
        bars.painted(drained.clone());
        assert_eq!(bars.damage(&drained).unwrap().count(), 0);

        let mismatched = vec![Rect::new(12, 1, 300, 2)];
        let fallback: Vec<_> = bars.damage(&mismatched).unwrap().collect();
        assert_eq!(
            fallback,
            initial.iter().copied().map(grow).collect::<Vec<_>>()
        );

        bars.invalidate();
        assert!(bars.damage(&drained).is_none());
    }
}
