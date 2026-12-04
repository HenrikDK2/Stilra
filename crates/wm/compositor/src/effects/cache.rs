use super::blur::{Grid, TILE};
use crate::{
    render::Damage,
    state::Surface,
    trace::{Event, Trace},
};
use std::collections::HashMap;
use wm_core::layout::Rect;

type Pixel = [u8; 4];
const BACKGROUND: Pixel = [30, 24, 21, 255];
const CAPACITY: usize = 1024; // 64 MiB of finished tiles.

#[derive(Hash, Eq, PartialEq, Clone, Copy)]
struct Key {
    x: i32,
    y: i32,
    radius: u16,
    frost: u8,
    scene: u64,
}

struct Entry {
    pixels: Vec<Pixel>,
    row_step: i32,
    sources: Vec<u32>,
    input: Rect,
}

#[derive(Default)]
pub struct Cache {
    quality: i32,
    tiles: HashMap<Key, Entry>,
}
fn overlaps(a: Rect, b: Rect) -> bool {
    let r = a.clip(b);
    r.w > 0 && r.h > 0
}

impl Cache {
    pub fn damage(&mut self, source: u32, area: Rect, dirty: &mut Damage) {
        let mut affected = 0;
        self.tiles.retain(|key, entry| {
            if overlaps(entry.input, area) && entry.sources.contains(&source) {
                affected += 1;
                dirty.add(Rect::new(key.x, key.y, TILE, TILE));
                false
            } else {
                true
            }
        });
        if affected > 64 && self.quality == 0 {
            self.quality = 16;
        }
    }

    pub fn paint(
        &mut self,
        scene: &[Surface],
        s: &Surface,
        area: Rect,
        frame: &mut [u8],
        stride: usize,
        trace: &mut Trace,
    ) -> bool {
        let c = s.content();
        let area = Rect::new(c.x, c.y, c.w.min(s.image_w), c.h.min(s.image_h)).clip(area);
        if self.quality == 16 {
            trace.push(Event::Number("blur-quality", 16));
            self.quality = 17;
        }
        let scale = if self.quality >= 16 { 16 } else { 4 };

        let mut recomputed = false;
        for ty in area.y / TILE..(area.y + area.h + TILE - 1) / TILE {
            for tx in area.x / TILE..(area.x + area.w + TILE - 1) / TILE {
                let (x, y) = (tx * TILE, ty * TILE);
                let r = Rect::new(x, y, TILE, TILE).clip(area);
                if r.w == 0 || r.h == 0 {
                    continue;
                }
                if s.effects.opacity == 100 && (!s.alpha || opaque(s, r)) {
                    for y in r.y..r.y + r.h {
                        let dst = y as usize * stride + r.x as usize;
                        let source = ((y - c.y) * s.image_w + r.x - c.x) as usize;
                        let len = r.w as usize;
                        frame.as_chunks_mut::<4>().0[dst..dst + len]
                            .copy_from_slice(&s.pixels.as_chunks::<4>().0[source..source + len]);
                    }
                    continue;
                }
                let grid = Grid::new(s.effects.blur, scale);
                let halo = grid.halo();
                let input = Rect::new(x - halo, y - halo, TILE + 2 * halo, TILE + 2 * halo);
                let lower = || {
                    (-2..=s.stack).flat_map(|layer| {
                        scene
                            .iter()
                            .take_while(move |p| layer != s.stack || p.id != s.id)
                            .filter(move |p| {
                                p.stack == layer && p.rect.is_some_and(|r| overlaps(r, input))
                            })
                    })
                };
                let mut signature = 0u64;
                for p in lower() {
                    let r = p.rect.unwrap();
                    for n in [
                        p.id,
                        r.x as u32,
                        r.y as u32,
                        r.w as u32,
                        r.h as u32,
                        p.active as u32,
                        p.effects.opacity as u32,
                        p.effects.blur as u32,
                        p.effects.frost as u32,
                    ] {
                        signature = (signature ^ u64::from(n)).wrapping_mul(1099511628211);
                    }
                }
                let key = Key {
                    x,
                    y,
                    radius: s.effects.blur,
                    frost: s.effects.frost,
                    scene: signature,
                };
                if self.tiles.len() >= CAPACITY && !self.tiles.contains_key(&key) {
                    self.tiles.clear();
                }
                let height = (frame.len() / 4 / stride) as i32;
                let entry = self.tiles.entry(key).or_insert_with(|| {
                    recomputed = true;
                    let sources: Vec<_> = lower().collect();
                    let row_step = if scale > 4 && s.effects.frost == 0 {
                        grid.scale.min(TILE)
                    } else {
                        1
                    };
                    let mut pixels = grid.tile(x, y, row_step, |sx, sy| {
                        let mut out = BACKGROUND;
                        let sx = sx.clamp(0, stride as i32 - 1);
                        let sy = sy.clamp(0, height - 1);
                        for p in &sources {
                            sample(p, sx, sy, &mut out);
                        }
                        out
                    });
                    if s.effects.frost > 0 {
                        super::frost::apply(&mut pixels, s.effects.frost);
                    }
                    Entry {
                        row_step,
                        pixels,
                        sources: sources.iter().map(|p| p.id).collect(),
                        input,
                    }
                });
                for sy in r.y..r.y + r.h {
                    let src = ((sy - y) / entry.row_step * TILE + r.x - x) as usize;
                    let dst = sy as usize * stride + r.x as usize;
                    let len = r.w as usize;
                    let source = ((sy - c.y) * s.image_w + r.x - c.x) as usize;
                    wm_sys::opacity::blend(
                        &mut frame.as_chunks_mut::<4>().0[dst..dst + len],
                        &s.pixels.as_chunks::<4>().0[source..source + len],
                        &entry.pixels[src..src + len],
                        s.effects.opacity,
                        s.alpha,
                    );
                }
            }
        }
        if recomputed {
            trace.push(Event::Number("blur", s.id.into()));
        }
        true
    }
}

fn opaque(s: &Surface, r: Rect) -> bool {
    let c = s.content();
    if s.opaque.covers(Rect::new(r.x - c.x, r.y - c.y, r.w, r.h)) {
        return true;
    }
    (r.y..r.y + r.h).all(|y| {
        let row = (y - c.y) as usize;
        if let Some(pixel) = s.solid_rows[row] {
            return pixel[3] == 255;
        }
        let start = row * s.image_w as usize + (r.x - c.x) as usize;
        s.pixels.as_chunks::<4>().0[start..start + r.w as usize]
            .iter()
            .all(|p| p[3] == 255)
    })
}

fn sample(s: &Surface, x: i32, y: i32, out: &mut Pixel) {
    let tile = s.rect.unwrap();
    if x < tile.x || y < tile.y || x >= tile.x + tile.w || y >= tile.y + tile.h {
        return;
    }
    let c = s.content();
    let (u, v) = (x - c.x, y - c.y);
    if u < 0 || v < 0 || u >= c.w || v >= c.h {
        if s.border {
            *out = if s.active {
                [218, 164, 68, 255]
            } else {
                [68, 62, 54, 255]
            };
        }
        return;
    }
    if u >= s.image_w || v >= s.image_h {
        return;
    }
    let pixel = s.pixels.as_chunks::<4>().0[v as usize * s.image_w as usize + u as usize];
    if !s.alpha && s.effects.opacity == 100 {
        *out = pixel;
        out[3] = 255;
        return;
    }
    super::blend(
        std::slice::from_mut(out),
        std::slice::from_ref(&pixel),
        s.effects.opacity,
        s.alpha && !s.force_opaque,
    );
}
