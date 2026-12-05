mod batch;
mod build;
mod prewarm;
use super::blur::{Grid, TILE};
use super::sample::{opaque, sample, translucent};
use super::tile::Entry;
use crate::{
    render::Damage,
    state::Surface,
    trace::{Event, Trace},
};

pub(crate) use prewarm::TOKEN;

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
    /// Region bounds that samples clamp into; zero without a blur region.
    limit: [i32; 4],
}

#[derive(Default)]
pub struct Cache {
    history: super::geometry::History,
    retained: usize,
    access: u64,
    warmed: HashSet<(u32, u16, u8)>,
    reduced: bool,
    repeated: Option<(u32, bool)>,
    invalidated_ns: u64,
    invalidated_tiles: usize,
    pub build_ns: u64,
    tiles: HashMap<Key, std::rc::Rc<Entry>>,
    prewarm: prewarm::Prewarm,
}

pub(super) fn overlaps(a: Rect, b: Rect) -> bool {
    let r = a.clip(b);
    r.w > 0 && r.h > 0
}

impl Cache {
    pub(crate) fn reset(&mut self) {
        let mut prewarm = std::mem::take(&mut self.prewarm);
        prewarm.discard();
        *self = Self {
            prewarm,
            ..Self::default()
        };
    }

    pub(crate) fn prewarm_ready(&mut self, dirty: &mut Damage) {
        self.prewarm.ready(dirty);
    }

    pub fn bytes(&self) -> usize {
        self.retained
    }

    pub fn geometry(
        &mut self,
        scene: super::Scene,
        dirty: &mut Damage,
        poll: &stilra_sys::event::Poll,
        trace: &mut Trace,
    ) {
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
        self.prewarm.start(poll, scene.bounds);
        self.publish_prewarm(scene, trace);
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

    #[expect(
        clippy::too_many_arguments,
        clippy::many_single_char_names,
        clippy::excessive_nesting,
        reason = "quality backlog: tile painting"
    )]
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

        let mut recomputed = 0;
        let mut fallback = None;
        let mut started = false;

        for ty in area.y / TILE..(area.y + area.h + TILE - 1) / TILE {
            for tx in area.x / TILE..(area.x + area.w + TILE - 1) / TILE {
                let (x, y) = (tx * TILE, ty * TILE);
                let r = Rect::new(x, y, TILE, TILE).clip(area);

                if r.w == 0 || r.h == 0 {
                    continue;
                }

                if s.full_opacity() && (!s.alpha || opaque(s, r)) {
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

                if !started {
                    started = true;

                    if self.defer_wallpaper(scene, s, area, tiles) {
                        trace.push(Event::Number("blur-prewarm-pending", s.id.into()));
                        fallback = Some(Entry {
                            generation: 0,
                            displaced: Default::default(),
                            used: Default::default(),
                            build_ns: 0,
                            row_step: 1,
                            pixels: vec![BACKGROUND; TILE as usize],
                            sources: Vec::new(),
                            input: area,
                        });
                    } else {
                        recomputed += self.cold_wallpaper(scene, s, area, tiles);
                    }
                }

                if let Some(entry) = &fallback {
                    entry.blend(s, r, x, y, frame, stride);
                    continue;
                }

                if s.stack_root.is_some()
                    && !s.blur_limited()
                    && self.warmed.insert((s.id, s.effects.blur, s.effects.frost))
                {
                    recomputed += self.warm(scene, s);
                }

                let (entry, fresh) = self.tile(scene, s, x, y);
                recomputed += u64::from(fresh);
                entry.blend(s, r, x, y, frame, stride);
            }
        }

        if recomputed != 0 {
            trace.push(Event::Number("blur-tiles", recomputed));
            trace.push(Event::Number("blur", s.id.into()));
        }

        true
    }
}
