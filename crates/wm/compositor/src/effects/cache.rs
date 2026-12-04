use super::blur::{Grid, TILE};
use super::sample::{opaque, sample, translucent};
use crate::{
    render::Damage,
    state::Surface,
    trace::{Event, Trace},
};
use std::collections::{HashMap, HashSet};
use wm_core::layout::Rect;

pub(super) type Pixel = [u8; 4];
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
    build_ns: u64,
    sources: Vec<u32>,
    input: Rect,
}

#[derive(Default)]
pub struct Cache {
    history: super::geometry::History,
    warmed: HashSet<(u32, u16, u8)>,
    reduced: bool,
    invalidated_ns: u64,
    invalidated_tiles: usize,
    pub build_ns: u64,
    tiles: HashMap<Key, std::rc::Rc<Entry>>,
}
pub(super) fn overlaps(a: Rect, b: Rect) -> bool {
    let r = a.clip(b);
    r.w > 0 && r.h > 0
}

impl Cache {
    pub fn geometry(&mut self, scene: super::Scene, dirty: &mut Damage) {
        self.warmed.retain(|&(id, radius, frost)| {
            scene.surfaces.iter().any(|s| {
                s.id == id
                    && s.stack_root.is_some()
                    && s.rect.is_some()
                    && (s.effects.blur, s.effects.frost) == (radius, frost)
            })
        });
        let tiles = &mut self.tiles;
        self.history.update(scene, dirty, |id, area, dirty| {
            tiles.retain(|key, entry| {
                if entry.sources.contains(&id) && overlaps(entry.input, area) {
                    dirty.add(Rect::new(key.x, key.y, TILE, TILE));
                    false
                } else {
                    true
                }
            });
        });
    }
    pub fn damage(&mut self, source: u32, area: Rect, dirty: &mut Damage) {
        self.tiles.retain(|key, entry| {
            if overlaps(entry.input, area) && entry.sources.contains(&source) {
                self.invalidated_tiles += 1;
                self.invalidated_ns = self.invalidated_ns.saturating_add(entry.build_ns);
                dirty.add(Rect::new(key.x, key.y, TILE, TILE));
                false
            } else {
                true
            }
        });
    }

    pub fn paint(
        &mut self,
        scene: super::Scene,
        s: &Surface,
        area: Rect,
        frame: &mut [u8],
        stride: usize,
        trace: &mut Trace,
    ) -> bool {
        let c = s.buffer_rect();
        let area = c.clip(s.content()).clip(area);
        let tiles = std::mem::take(&mut self.invalidated_tiles);
        let cost = std::mem::take(&mut self.invalidated_ns);
        if !self.reduced && tiles >= 8 && cost > 3_000_000 {
            trace.push(Event::Number("blur-quality", 32));
            self.reduced = true;
        }
        let mut recomputed = 0u64;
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
                if s.stack_root.is_some()
                    && self.warmed.insert((s.id, s.effects.blur, s.effects.frost))
                {
                    recomputed += self.warm(scene, s);
                }
                let (entry, fresh) = self.tile(scene, s, x, y);
                recomputed += u64::from(fresh);
                for sy in r.y..r.y + r.h {
                    let src = ((sy - y) / entry.row_step * TILE + r.x - x) as usize;
                    let dst = sy as usize * stride + r.x as usize;
                    let len = r.w as usize;
                    let source = ((sy - c.y) * s.image_w + r.x - c.x) as usize;
                    let next = if entry.row_step == 1 {
                        src
                    } else {
                        src + TILE as usize
                    };
                    let weight = (((sy - y) % entry.row_step) * 256 / entry.row_step) as u8;
                    wm_sys::opacity::blend(
                        &mut frame.as_chunks_mut::<4>().0[dst..dst + len],
                        &s.pixels.as_chunks::<4>().0[source..source + len],
                        &entry.pixels[src..src + len],
                        &entry.pixels[next..next + len],
                        weight,
                        s.effects.opacity,
                        s.alpha,
                    );
                }
            }
        }
        if recomputed != 0 {
            trace.push(Event::Number("blur-tiles", recomputed));
            trace.push(Event::Number("blur", s.id.into()));
        }
        true
    }
    fn warm(&mut self, scene: super::Scene, s: &Surface) -> u64 {
        // Output coordinates keep this snapshot stationary while its owner moves.
        let cols = (scene.bounds.w + TILE - 1) / TILE;
        let rows = (scene.bounds.h + TILE - 1) / TILE;
        if i64::from(cols) * i64::from(rows) > CAPACITY as i64 {
            return 0;
        }
        let mut built = 0;
        for ty in 0..rows {
            for tx in 0..cols {
                built += u64::from(self.tile(scene, s, tx * TILE, ty * TILE).1);
            }
        }
        built
    }
    fn tile(
        &mut self,
        scene: super::Scene,
        s: &Surface,
        x: i32,
        y: i32,
    ) -> (std::rc::Rc<Entry>, bool) {
        let scale = if self.reduced { 32 } else { 4 };
        let grid = Grid::new(s.effects.blur, scale);
        let halo = grid.halo();
        let input = Rect::new(x - halo, y - halo, TILE + 2 * halo, TILE + 2 * halo);
        let lower = || {
            scene
                .ordered()
                .take_while(|p| p.id != s.id)
                .filter(|p| p.rect.is_some_and(|r| overlaps(r, input)))
        };
        let mut signature = 0u64;
        for p in lower() {
            let r = p.rect.unwrap();
            let b = p.buffer_rect();
            for n in [
                p.id,
                r.x as u32,
                r.y as u32,
                r.w as u32,
                r.h as u32,
                b.x as u32,
                b.y as u32,
                b.w as u32,
                b.h as u32,
                p.border as u32,
                (p.active
                    && p.border
                    && crate::render::edges(r).iter().any(|e| overlaps(*e, input)))
                    as u32,
                p.force_opaque as u32,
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
        if let Some(entry) = self.tiles.get(&key) {
            return (entry.clone(), false);
        }
        let start = wm_sys::time::monotonic_ns();
        let sources: Vec<_> = lower().collect();
        let row_step = if (scale > 4 || s.stack_root.is_some()) && s.effects.frost == 0 {
            grid.scale.min(TILE)
        } else {
            1
        };
        let mut nested = HashMap::new();
        let mut pixels = grid.tile(x, y, row_step, !self.reduced, |sx, sy| {
            let sx = sx.clamp(0, scene.bounds.w - 1);
            let sy = sy.clamp(0, scene.bounds.h - 1);
            let mut out = BACKGROUND;
            for p in &sources {
                if (p.effects.blur > 0 || p.effects.frost > 0) && translucent(p, sx, sy) {
                    let (tx, ty) = (sx / TILE * TILE, sy / TILE * TILE);
                    let entry = nested
                        .entry((p.id, tx, ty))
                        .or_insert_with(|| self.tile(scene, p, tx, ty).0);
                    let offset = ((sy - ty) / entry.row_step * TILE + sx - tx) as usize;
                    out = entry.pixels[offset];
                    if entry.row_step > 1 {
                        let frac = (sy - ty) % entry.row_step;
                        for (a, b) in out.iter_mut().zip(entry.pixels[offset + TILE as usize]) {
                            *a = (i32::from(*a)
                                + ((i32::from(b) - i32::from(*a)) * frac + entry.row_step / 2)
                                    .div_euclid(entry.row_step))
                                as u8;
                        }
                    }
                }
                sample(p, sx, sy, &mut out);
            }
            out
        });
        if s.effects.frost > 0 {
            super::frost::apply(&mut pixels, s.effects.frost);
        }
        let mut dependencies: Vec<_> = sources.iter().map(|p| p.id).collect();
        let mut input = input;
        for tile in nested.values() {
            for id in &tile.sources {
                if !dependencies.contains(id) {
                    dependencies.push(*id);
                }
            }
            let other = tile.input;
            let (left, top) = (input.x.min(other.x), input.y.min(other.y));
            input = Rect::new(
                left,
                top,
                (input.x + input.w).max(other.x + other.w) - left,
                (input.y + input.h).max(other.y + other.h) - top,
            );
        }
        let build_ns = wm_sys::time::monotonic_ns() - start;
        self.build_ns = self.build_ns.saturating_add(build_ns);
        let entry = std::rc::Rc::new(Entry {
            build_ns,
            row_step,
            pixels,
            sources: dependencies,
            input,
        });
        if self.tiles.len() >= CAPACITY {
            self.tiles.clear();
        }
        self.tiles.insert(key, entry.clone());
        (entry, true)
    }
}
