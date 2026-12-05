//! One in-flight software backdrop build. Only the renderer publishes tiles.
use super::*;
use crate::effects::{Scene, backdrop::Image};
use std::os::fd::AsFd;
use stilra_sys::{event::Poll, memory::PixelLease, pool::Background};

pub(crate) const TOKEN: u64 = 16;
const MIN_TILES: i32 = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    key: Key,
    source: u32,
    generation: u64,
    target: u32,
    tiles: Rect,
    bounds: Rect,
    buffer: Rect,
    row_step: i32,
}

impl Request {
    fn new<'a>(scene: Scene<'a>, target: &Surface, reduced: bool) -> Option<(Self, &'a Surface)> {
        if target.blur_limited() || target.full_opacity() {
            return None;
        }

        let visible = target
            .content()
            .clip(target.buffer_rect())
            .clip(scene.bounds);
        let area = if target.stack_root.is_some() {
            scene.bounds
        } else {
            visible
        };
        let (x, y) = (area.x / TILE, area.y / TILE);
        let cols = (area.x + area.w + TILE - 1) / TILE - x;
        let rows = (area.y + area.h + TILE - 1) / TILE - y;
        let count = i64::from(cols) * i64::from(rows);

        if visible.w == 0
            || visible.h == 0
            || count < i64::from(MIN_TILES)
            || count > (BYTE_LIMIT / (TILE_BYTES + size_of::<Entry>() + 4)) as i64
        {
            return None;
        }

        let mut lower = scene
            .ordered()
            .take_while(|surface| surface.id != target.id)
            .filter(|surface| surface.rect.is_some());
        let source = lower.next()?;

        if lower.next().is_some()
            || source.stack >= 0
            || source.effects.blur != 0
            || source.effects.frost != 0
            || source.pixels.len() > BYTE_LIMIT
            || Image::from_sources(&[source], scene.bounds, scene.bounds).is_none()
        {
            return None;
        }

        let (signature, _) = scene.backdrop(target, scene.bounds);
        let radius = target.effects.blur;
        let frost = target.effects.frost;

        let row_step = if (reduced || target.stack_root.is_some()) && frost == 0 {
            Grid::new(radius).scale.min(TILE)
        } else {
            1
        };

        Some((
            Self {
                key: Key {
                    x: 0,
                    y: 0,
                    radius,
                    frost,
                    scene: signature,
                    sole: false,
                    limit: [0; 4],
                },
                source: source.id,
                generation: source.commit_generation,
                target: target.id,
                tiles: Rect::new(x, y, cols, rows),
                bounds: scene.bounds,
                buffer: source.buffer_rect(),
                row_step,
            },
            source,
        ))
    }

    fn build(self, lease: PixelLease, width: usize) -> Option<Built> {
        let start = stilra_sys::time::monotonic_ns();
        let bytes = snapshot(lease)?;
        let image = Image::new(&bytes, width, self.buffer, self.bounds);
        let repeated = image.repeated_rows(self.source, &mut None);
        let grid = Grid::new(self.key.radius);
        let count = (self.tiles.w * self.tiles.h) as usize;
        let mut tiles: Vec<(Key, Entry)> = Vec::with_capacity(count);
        let halo = grid.halo();

        for row in self.tiles.y..self.tiles.y + self.tiles.h {
            for col in self.tiles.x..self.tiles.x + self.tiles.w {
                let (x, y) = (col * TILE, row * TILE);
                let above = tiles
                    .len()
                    .checked_sub(self.tiles.w as usize)
                    .map(|index| &tiles[index].1);
                let pixels = image.tile(
                    (x, y),
                    &grid,
                    self.row_step,
                    repeated,
                    0..TILE,
                    self.key.frost,
                    above,
                );
                tiles.push((
                    Key { x, y, ..self.key },
                    Entry {
                        generation: self.generation,
                        displaced: Default::default(),
                        used: Default::default(),
                        build_ns: 0,
                        row_step: self.row_step,
                        pixels,
                        sources: vec![self.source],
                        input: Rect::new(x - halo, y - halo, TILE + 2 * halo, TILE + 2 * halo),
                    },
                ));
            }
        }

        let elapsed = stilra_sys::time::monotonic_ns() - start;

        for (_, entry) in &mut tiles {
            entry.build_ns = elapsed / count as u64;
        }

        Some(Built {
            request: self,
            tiles,
            elapsed,
        })
    }
}

/// Release the revocable lease before filtering. The next commit can interrupt
/// the snapshot at a band boundary.
fn snapshot(lease: PixelLease) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(lease.bytes().len());

    for band in lease.bytes().chunks(64 * 1024) {
        if lease.revoked() {
            return None;
        }

        bytes.extend_from_slice(band);
    }

    Some(bytes)
}

struct Built {
    request: Request,
    tiles: Vec<(Key, Entry)>,
    elapsed: u64,
}

struct Pending {
    request: Request,
    damage: Rect,
}

struct Job {
    request: Request,
    lease: PixelLease,
    width: usize,
}

impl Job {
    fn build(self) -> Option<Built> {
        self.request.build(self.lease, self.width)
    }
}

#[derive(Default)]
pub(super) struct Prewarm {
    worker: Option<Background<Option<Built>, Job>>,
    results: Vec<Option<Built>>,
    pending: Option<Pending>,
    changed_source: Option<u32>,
}

impl Prewarm {
    pub(super) fn start(&mut self, poll: &Poll, bounds: Rect) {
        let cols = (bounds.w + TILE - 1) / TILE;
        let rows = (bounds.h + TILE - 1) / TILE;

        if self.worker.is_none()
            && i64::from(cols) * i64::from(rows) >= i64::from(MIN_TILES)
            && let Ok(worker) = Background::with_jobs("blur", Job::build)
            && poll.watch(worker.as_fd(), TOKEN).is_ok()
        {
            self.worker = Some(worker);
        }
    }

    fn queue(&mut self, request: Request, source: &Surface, area: Rect) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };

        if let Some(pending) = &mut self.pending {
            if pending.request.target != request.target
                || pending.request.generation != request.generation
            {
                return false;
            }

            pending.damage = pending.damage.union(area);
        } else {
            let width = source.image_w as usize;
            let lease = source.pixels.lend();
            worker.submit(Job {
                request,
                lease,
                width,
            });
            self.pending = Some(Pending {
                request,
                damage: area,
            });
        }

        true
    }

    pub(super) fn ready(&mut self, dirty: &mut Damage) {
        if let Some(worker) = &self.worker {
            worker.finished(&mut self.results);
        }

        if !self.results.is_empty()
            && let Some(pending) = &self.pending
        {
            dirty.add(pending.damage);
        }
    }

    pub(super) fn discard(&mut self) {
        if !self.results.is_empty() {
            self.pending = None;
        }

        self.results.clear();
    }
}

impl Cache {
    pub(super) fn defer_wallpaper(
        &mut self,
        scene: Scene,
        surface: &Surface,
        area: Rect,
        invalidated: usize,
    ) -> bool {
        let cold_float = surface.stack_root.is_some()
            && !self
                .warmed
                .contains(&(surface.id, surface.effects.blur, surface.effects.frost));

        if invalidated != 0
            || (self.prewarm.pending.is_none() && !cold_float && !self.tiles.is_empty())
        {
            return false;
        }

        Request::new(scene, surface, self.reduced).is_some_and(|(request, source)| {
            self.prewarm.changed_source != Some(source.id)
                && self.prewarm.queue(request, source, area)
        })
    }

    pub(super) fn publish_prewarm(&mut self, scene: Scene, trace: &mut Trace) {
        self.prewarm.changed_source = None;
        let Some(result) = self.prewarm.results.pop() else {
            return;
        };

        if let Some(pending) = self.prewarm.pending.take()
            && scene.surfaces.iter().any(|source| {
                source.id == pending.request.source
                    && source.commit_generation != pending.request.generation
            })
        {
            // Let the damage-driven cache handle a backdrop that changed mid-build.
            self.prewarm.changed_source = Some(pending.request.source);
        }

        let Some(built) = result else { return };
        let Some(surface) = scene
            .surfaces
            .iter()
            .find(|surface| surface.id == built.request.target)
        else {
            return;
        };

        if Request::new(scene, surface, self.reduced).map(|(request, _)| request)
            != Some(built.request)
        {
            return;
        }

        let count = built.tiles.len() as u64;

        for (key, entry) in built.tiles {
            entry.used.set(self.access);
            self.store(key, std::rc::Rc::new(entry));
        }

        self.warmed.insert((
            surface.id,
            built.request.key.radius,
            built.request.key.frost,
        ));
        trace.push(Event::Number("blur-prewarm-ns", built.elapsed));
        trace.push(Event::Number("blur-tiles", count));
        trace.push(Event::Number("blur", surface.id.into()));
    }
}
