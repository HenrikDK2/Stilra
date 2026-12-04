mod batch;
use super::blur::{Grid, TILE};
use super::sample::{opaque, sample, translucent};
use super::tile::Entry;
use crate::{
    render::Damage,
    state::Surface,
    trace::{Event, Trace},
};
use std::collections::{HashMap, HashSet};
use wm_core::layout::Rect;

pub(super) type Pixel = [u8; 4];
const BACKGROUND: Pixel = [30, 24, 21, 255];
const BYTE_LIMIT: usize = 64 * 1024 * 1024;
const TILE_BYTES: usize = (TILE * TILE * 4) as usize;

#[derive(Hash, Eq, PartialEq, Clone, Copy)]
struct Key {
    x: i32,
    y: i32,
    radius: u16,
    frost: u8,
    scene: u64,
    sole: bool,
}

#[derive(Default)]
pub struct Cache {
    history: super::geometry::History,
    retained: usize,
    access: u64,
    warmed: HashSet<(u32, u16, u8)>,
    reduced: bool,
    clients: super::tile::PeriodicClients,
    repeated: Option<(u32, bool)>,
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
    pub fn bytes(&self) -> usize {
        self.retained
    }

    pub fn geometry(&mut self, scene: super::Scene, dirty: &mut Damage) {
        self.clients.prune(scene);
        self.repeated = None;
        self.warmed.retain(|&(id, radius, frost)| {
            scene.surfaces.iter().any(|s| {
                s.id == id
                    && s.stack_root.is_some()
                    && s.rect.is_some()
                    && (s.effects.blur, s.effects.frost) == (radius, frost)
            })
        });
        self.history.update(scene, dirty, |id, area, dirty| {
            self.tiles.retain(|key, entry| {
                if entry.sources.contains(&id) && overlaps(entry.input, area) {
                    dirty.add(Rect::new(key.x, key.y, TILE, TILE));
                    if key.sole
                        && scene
                            .surfaces
                            .iter()
                            .any(|p| p.id == id && p.commit_generation == entry.generation)
                    {
                        entry.displaced.set(true);
                        return true;
                    }
                    self.retained -= entry.bytes();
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
                self.retained -= entry.bytes();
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
        if area.w == 0 || area.h == 0 {
            return true;
        }
        let tiles = std::mem::take(&mut self.invalidated_tiles);
        let cost = std::mem::take(&mut self.invalidated_ns);
        if !self.reduced && tiles >= 8 && cost > 3_000_000 {
            trace.push(Event::Number(
                "blur-quality",
                Grid::new(s.effects.blur).scale as u64,
            ));
            self.reduced = true;
        }
        let mut recomputed = self.cold_wallpaper(scene, s, area, tiles);
        for ty in area.y / TILE..(area.y + area.h + TILE - 1) / TILE {
            let mut stripe = super::tile::Stripe::default();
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
                        let row = &mut frame.as_chunks_mut::<4>().0[dst..dst + len];
                        if let Some(color) = s.solid_rows.get((y - c.y) as usize).copied().flatten()
                        {
                            row.fill(color);
                        } else {
                            row.copy_from_slice(&s.pixels.as_chunks::<4>().0[source..source + len]);
                        }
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
                let repeated = || self.clients.repeated(s, area);
                let r = stripe.unique_rows(&entry, s, r, repeated, frame, stride);
                entry.blend(s, r, x, y, frame, stride);
            }
            stripe.finish(frame, stride);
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
        if i64::from(cols) * i64::from(rows) > (BYTE_LIMIT / TILE_BYTES) as i64 {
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
        let grid = Grid::new(s.effects.blur);
        let halo = grid.halo();
        let input = Rect::new(x - halo, y - halo, TILE + 2 * halo, TILE + 2 * halo);
        let lower = || {
            scene
                .ordered()
                .take_while(|p| p.id != s.id)
                .filter(|p| p.rect.is_some_and(|r| overlaps(r, input)))
        };
        let (signature, sole) = scene.backdrop(s, input);
        let key = Key {
            x,
            y,
            radius: s.effects.blur,
            frost: s.effects.frost,
            scene: signature,
            sole: sole.is_some(),
        };
        self.access = self.access.wrapping_add(1);
        if let Some(entry) = self.tiles.get(&key)
            && (!entry.displaced.get()
                || sole.is_some_and(|p| p.commit_generation == entry.generation))
        {
            entry.displaced.set(false);
            entry.used.set(self.access);
            return (entry.clone(), false);
        }
        if let Some(stale) = self.tiles.remove(&key) {
            self.retained -= stale.bytes();
        }
        let previous = self.build_ns;
        let start = wm_sys::time::monotonic_ns();
        let sources: Vec<_> = lower().collect();
        let row_step = if (self.reduced || s.stack_root.is_some()) && s.effects.frost == 0 {
            grid.scale.min(TILE)
        } else {
            1
        };
        let mut nested = HashMap::new();
        let direct = super::backdrop::Image::from_sources(&sources, input, scene.bounds);
        let pixels = if sources.is_empty() {
            super::frost::finish(vec![BACKGROUND; TILE as usize], s.effects.frost)
        } else if let Some((id, image)) = direct {
            let repeated = image.repeated_rows(id, &mut self.repeated);
            let above = self
                .tiles
                .get(&Key { y: y - TILE, ..key })
                .map(AsRef::as_ref);
            image.tile((x, y), &grid, row_step, repeated, s.effects.frost, above)
        } else {
            let pixels = grid.tile(x, y, row_step, false, |sx, sy| {
                let sx = sx.clamp(0, scene.bounds.w - 1);
                let sy = sy.clamp(0, scene.bounds.h - 1);
                let mut out = BACKGROUND;
                for p in &sources {
                    if (p.effects.blur > 0 || p.effects.frost > 0) && translucent(p, sx, sy) {
                        let (tx, ty) = (sx / TILE * TILE, sy / TILE * TILE);
                        let entry = nested
                            .entry((p.id, tx, ty))
                            .or_insert_with(|| self.tile(scene, p, tx, ty).0);
                        out = entry.pixel(sx - tx, sy - ty);
                    }
                    sample(p, sx, sy, &mut out);
                }
                out
            });
            super::frost::finish(pixels, s.effects.frost)
        };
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
        self.build_ns = previous.saturating_add(build_ns);
        let entry = std::rc::Rc::new(Entry {
            used: std::cell::Cell::new(self.access),
            generation: sole.map_or(0, |p| p.commit_generation),
            displaced: std::cell::Cell::new(false),
            build_ns,
            row_step,
            pixels,
            sources: dependencies,
            input,
        });
        let bytes = entry.bytes();
        if bytes <= BYTE_LIMIT {
            while self.retained + bytes > BYTE_LIMIT {
                let oldest = self
                    .tiles
                    .iter()
                    .min_by_key(|(_, e)| e.used.get())
                    .map(|(k, _)| *k)
                    .unwrap();
                self.retained -= self.tiles.remove(&oldest).unwrap().bytes();
            }
            self.retained += bytes;
            self.tiles.insert(key, entry.clone());
        }
        (entry, true)
    }
}
