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
    /// Logical union of the bars, the damage of a bar frame.
    area: Option<Rect>,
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
            area: None,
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

    /// The canvas already shows these `fills` and nothing else changed.
    pub fn unchanged(&self, fills: &[Rect]) -> bool {
        !self.full && self.fills == fills
    }

    /// Keep the pixels under every bar of `stack`, painted without bars.
    pub fn capture(&mut self, stack: &Stack, pixels: &[u32], stride: usize, scale: Scale) {
        let rows = pixels.len() / stride.max(1);
        let canvas = Rect::new(0, 0, stride as i32, rows as i32);
        self.size = (stride, pixels.len());
        let mut spare = std::mem::take(&mut self.backdrops);
        self.area = None;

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
            self.area = Some(self.area.map_or(area, |union| union.union(area)));
        }
    }

    /// Logical damage of a bar frame, if bars were captured.
    pub fn area(&self) -> Option<Rect> {
        self.area.map(grow)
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
