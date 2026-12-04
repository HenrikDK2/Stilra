use super::{blur::TILE, cache::Pixel};
use crate::state::Surface;
use wm_core::layout::Rect;
pub(super) struct Entry {
    pub used: std::cell::Cell<u64>,
    pub pixels: Vec<Pixel>,
    pub row_step: i32,
    pub phases: i32,
    pub build_ns: u64,
    pub sources: Vec<u32>,
    pub input: Rect,
}

impl Entry {
    pub fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.pixels.capacity() * size_of::<Pixel>()
            + self.sources.capacity() * size_of::<u32>()
    }
    fn offset(&self, x: i32, y: i32) -> usize {
        ((y / self.row_step * self.phases + (y & (self.phases - 1))) * TILE + x) as usize
    }

    pub fn blend(&self, s: &Surface, r: Rect, x: i32, y: i32, frame: &mut [u8], stride: usize) {
        let c = s.buffer_rect();
        for sy in r.y..r.y + r.h {
            let src = self.offset(r.x - x, sy - y);
            let dst = sy as usize * stride + r.x as usize;
            let len = r.w as usize;
            let source = ((sy - c.y) * s.image_w + r.x - c.x) as usize;
            let next = if self.row_step == 1 {
                src
            } else {
                src + (TILE * self.phases) as usize
            };
            let weight = (((sy - y) % self.row_step) * 256 / self.row_step) as u8;
            wm_sys::opacity::blend(
                &mut frame.as_chunks_mut::<4>().0[dst..dst + len],
                &s.pixels.as_chunks::<4>().0[source..source + len],
                wm_sys::opacity::Backdrop::Rows(
                    &self.pixels[src..src + len],
                    &self.pixels[next..next + len],
                    weight,
                ),
                s.effects.opacity,
                s.alpha,
            );
        }
    }
    pub fn pixel(&self, x: i32, y: i32) -> Pixel {
        let offset = self.offset(x, y);
        let mut out = self.pixels[offset];
        if self.row_step > 1 {
            let frac = y % self.row_step;
            for (a, b) in out
                .iter_mut()
                .zip(self.pixels[offset + (TILE * self.phases) as usize])
            {
                *a = (i32::from(*a)
                    + ((i32::from(b) - i32::from(*a)) * frac + self.row_step / 2)
                        .div_euclid(self.row_step)) as u8;
            }
        }
        out
    }
}
