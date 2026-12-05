use super::{Rect, edges};
/// Common damage fits inline. An exact pixel mask handles arbitrarily fragmented
/// damage without growing a vector or repainting the gaps between rectangles.
pub struct Damage {
    rects: [Rect; 64],
    len: usize,
    bounds: Rect,
    overflow: Vec<u64>,
    fragmented: bool,
}

impl Damage {
    pub fn new(w: i32, h: i32) -> Self {
        Self {
            rects: [Rect::default(); 64],
            len: 0,
            bounds: Rect::new(0, 0, w, h),
            overflow: vec![0; (w as usize * h as usize).div_ceil(64)],
            fragmented: false,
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

        if self.fragmented {
            self.overflow.fill(0);
            self.fragmented = false
        }
    }

    pub fn add(&mut self, r: Rect) {
        let r = r.clip(self.bounds);

        if r.w == 0 || r.h == 0 || self.rects[..self.len].iter().any(|b| r.clip(*b) == r) {
            return;
        }

        if r == self.bounds {
            self.clear()
        }

        if self.len < self.rects.len() {
            self.rects[self.len] = r;
            self.len += 1;
            return;
        }

        self.fragmented = true;

        for y in r.y..r.y + r.h {
            let start = (y * self.bounds.w + r.x) as usize;
            let end = start + r.w as usize;

            for (word, bits) in self
                .overflow
                .iter_mut()
                .enumerate()
                .take(end.div_ceil(64))
                .skip(start / 64)
            {
                let low = start.saturating_sub(word * 64);
                let high = (end - word * 64).min(64);
                *bits |= (u64::MAX << low) & (u64::MAX >> (64 - high));
            }
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = Rect> + '_ {
        let width = self.bounds.w as usize;

        let limit = if self.fragmented {
            width * self.bounds.h as usize
        } else {
            0
        };
        let bit = |i: usize| self.overflow[i / 64] & (1 << (i % 64)) != 0;
        let mut i = 0;

        self.rects[..self.len]
            .iter()
            .copied()
            .chain(std::iter::from_fn(move || {
                while i < limit {
                    let offset = i % 64;
                    let remaining = self.overflow[i / 64] >> offset;

                    if remaining != 0 {
                        i += remaining.trailing_zeros() as usize;
                        break;
                    }

                    i = (i + 64 - offset).min(limit);
                }

                if i == limit {
                    return None;
                }

                let start = i;
                let end = (start / width + 1) * width;

                while i < end && bit(i) {
                    i += 1
                }

                Some(Rect::new(
                    (start % width) as i32,
                    (start / width) as i32,
                    (i - start) as i32,
                    1,
                ))
            }))
    }

    /// Overflow spans follow the inline rectangles and are disjoint from one another.
    pub(super) fn previous(&self, index: usize) -> &[Rect] {
        &self.rects[..index.min(self.len)]
    }

    /// Add only the exposed portion of a previous placement.
    pub fn outside(&mut self, r: Rect, cover: Rect) {
        let r = r.clip(self.bounds);
        let i = r.clip(cover);

        if i.w == 0 || i.h == 0 {
            self.add(r);
            return;
        }

        let right = i.x + i.w;
        let bottom = i.y + i.h;
        self.add(Rect::new(r.x, r.y, r.w, i.y - r.y));
        self.add(Rect::new(r.x, bottom, r.w, r.y + r.h - bottom));
        self.add(Rect::new(r.x, i.y, i.x - r.x, i.h));
        self.add(Rect::new(right, i.y, r.x + r.w - right, i.h));
    }

    /// Damages the border strips of tile `r`, `border_width` pixels wide.
    pub fn borders(&mut self, r: Rect, border_width: i32) {
        for edge in edges(r, border_width) {
            self.add(edge)
        }
    }
}
