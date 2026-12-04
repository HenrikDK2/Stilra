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
            wm_sys::opacity::blend(
                &mut frame.as_chunks_mut::<4>().0[dst..dst + len],
                source,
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

#[derive(Default)]
pub(super) struct PeriodicClients(std::collections::HashMap<u32, (u64, bool)>);

impl PeriodicClients {
    pub fn prune(&mut self, scene: super::Scene) {
        self.0
            .retain(|id, _| scene.surfaces.iter().any(|s| s.id == *id));
    }

    pub fn repeated(&mut self, s: &Surface, area: Rect) -> bool {
        if let Some(&(generation, result)) = self.0.get(&s.id)
            && generation == s.commit_generation
        {
            return result;
        }
        let bytes = s.pixels.len();
        if i64::from(area.w) * i64::from(area.h) * 16 < bytes as i64 {
            return false;
        }
        let offset = s.image_w as usize * 4 * 16;
        let result = s.pixels[offset..] == s.pixels[..bytes - offset];
        self.0.insert(s.id, (s.commit_generation, result));
        result
    }
}

// Adjacent periodic tiles can copy complete scanlines after their first period.
#[derive(Default)]
pub(super) struct Stripe(Option<Rect>);

impl Stripe {
    pub fn unique_rows(
        &mut self,
        entry: &Entry,
        s: &Surface,
        r: Rect,
        repeated: impl FnOnce() -> bool,
        frame: &mut [u8],
        stride: usize,
    ) -> Rect {
        const PERIOD: i32 = 16;
        if r.h <= PERIOD || s.alpha || !entry.periodic() {
            return r;
        }
        if !repeated() {
            return r;
        }
        if let Some(span) = &mut self.0
            && span.x + span.w == r.x
        {
            span.w += r.w;
        } else {
            self.finish(frame, stride);
            self.0 = Some(r);
        }
        Rect { h: PERIOD, ..r }
    }

    pub fn finish(&mut self, frame: &mut [u8], stride: usize) {
        let Some(span) = self.0.take() else { return };
        let row_bytes = span.w as usize * 4;
        let stride = stride * 4;
        let start = span.y as usize * stride + span.x as usize * 4;
        for row in 16..span.h as usize {
            let src = start + (row % 16) * stride;
            frame.copy_within(src..src + row_bytes, start + row * stride);
        }
    }
}
