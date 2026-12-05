use super::{blur::TILE, cache::Pixel};
use crate::state::Surface;
use wm_core::layout::Rect;
pub(super) struct Entry {
    pub generation: u64,
    pub displaced: std::cell::Cell<bool>,
    pub used: std::cell::Cell<u64>,
    pub pixels: Vec<Pixel>,
    pub row_step: i32,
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

    pub fn periodic(&self) -> bool {
        self.pixels.len() == TILE as usize
            || (self.row_step == 1 && self.pixels.len() == (16 * TILE) as usize)
    }

    fn offset(&self, x: i32, y: i32) -> usize {
        if self.pixels.len() == TILE as usize {
            return x as usize;
        }

        if self.row_step == 1 && self.pixels.len() == (16 * TILE) as usize {
            return ((y % 16) * TILE + x) as usize;
        }

        ((y / self.row_step) * TILE + x) as usize
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "quality backlog: group related parameters"
    )]
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    pub fn blend(&self, s: &Surface, r: Rect, x: i32, y: i32, frame: &mut [u8], stride: usize) {
        let c = s.buffer_rect();

        for sy in r.y..r.y + r.h {
            let src = self.offset(r.x - x, sy - y);
            let dst = sy as usize * stride + r.x as usize;
            let len = r.w as usize;
            let source = ((sy - c.y) * s.image_w + r.x - c.x) as usize;

            let next = if self.row_step == 1 || self.pixels.len() == TILE as usize {
                src
            } else {
                src + TILE as usize
            };
            let weight = (((sy - y) % self.row_step) * 256 / self.row_step) as u8;
            let solid;
            let source =
                if let Some(color) = s.solid_rows.get((sy - c.y) as usize).copied().flatten() {
                    solid = [color; TILE as usize];
                    &solid[..len]
                } else {
                    &s.pixels.as_chunks::<4>().0[source..source + len]
                };
            crate::handlers::alpha_modifier::blend(
                &mut frame.as_chunks_mut::<4>().0[dst..dst + len],
                source,
                stilra_sys::opacity::Backdrop::Rows(
                    &self.pixels[src..src + len],
                    &self.pixels[next..next + len],
                    weight,
                ),
                s.effects.opacity,
                s.alpha_modifier.current(),
                s.alpha,
            );
        }
    }

    pub fn pixel(&self, x: i32, y: i32) -> Pixel {
        let offset = self.offset(x, y);
        let mut out = self.pixels[offset];

        if self.row_step > 1 && self.pixels.len() > TILE as usize {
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
