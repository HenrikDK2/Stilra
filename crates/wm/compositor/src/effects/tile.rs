use super::{blur::TILE, cache::Pixel};
use crate::state::Surface;
use wm_core::layout::Rect;
pub(super) struct Entry {
    pub pixels: Vec<Pixel>,
    pub row_step: i32,
    pub build_ns: u64,
    pub sources: Vec<u32>,
    pub input: Rect,
}

impl Entry {
    pub fn blend(&self, s: &Surface, r: Rect, x: i32, y: i32, frame: &mut [u8], stride: usize) {
        let c = s.buffer_rect();
        for sy in r.y..r.y + r.h {
            let src = ((sy - y) / self.row_step * TILE + r.x - x) as usize;
            let dst = sy as usize * stride + r.x as usize;
            let len = r.w as usize;
            let source = ((sy - c.y) * s.image_w + r.x - c.x) as usize;
            let next = if self.row_step == 1 {
                src
            } else {
                src + TILE as usize
            };
            let weight = (((sy - y) % self.row_step) * 256 / self.row_step) as u8;
            wm_sys::opacity::blend(
                &mut frame.as_chunks_mut::<4>().0[dst..dst + len],
                &s.pixels.as_chunks::<4>().0[source..source + len],
                &self.pixels[src..src + len],
                &self.pixels[next..next + len],
                weight,
                s.effects.opacity,
                s.alpha,
            );
        }
    }
    pub fn pixel(&self, x: i32, y: i32) -> Pixel {
        let offset = (y / self.row_step * TILE + x) as usize;
        let mut out = self.pixels[offset];
        if self.row_step > 1 {
            let frac = y % self.row_step;
            for (a, b) in out.iter_mut().zip(self.pixels[offset + TILE as usize]) {
                *a = (i32::from(*a)
                    + ((i32::from(b) - i32::from(*a)) * frac + self.row_step / 2)
                        .div_euclid(self.row_step)) as u8;
            }
        }
        out
    }
}
