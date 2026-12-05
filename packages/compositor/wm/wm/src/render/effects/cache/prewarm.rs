//! One in-flight software backdrop build. Only the renderer publishes tiles.
use super::batch::{WallpaperTiles, tile_range, wallpaper_source};
use super::*;
use crate::effects::{Scene, backdrop::Image};
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex};
use stilra_sys::{event::Poll, memory::PixelLease, pool::Background};

pub(crate) const TOKEN: u64 = 16;
const MIN_TILES: i32 = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    batch: WallpaperTiles,
    target: u32,
    tiles: Rect,
    bounds: Rect,
    buffer: Rect,
}

struct WallpaperRequest<'a> {
    request: Request,
    source: &'a Surface,
    image: Image<'a>,
}

impl Request {
    #[inline(never)]
    fn for_wallpaper<'a>(
        scene: Scene<'a>,
        target: &Surface,
        reduced: bool,
    ) -> Option<WallpaperRequest<'a>> {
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

        if visible.w == 0 || visible.h == 0 {
            return None;
        }

        let tiles = tile_range(area)?;
        let (source, image) = wallpaper_source(scene, target)?;

        if source.stack >= 0 || source.pixels.len() > BYTE_LIMIT {
            return None;
        }

        let mut batch = WallpaperTiles::new(
            scene,
            target,
            source.id,
            reduced || target.stack_root.is_some(),
        );
        batch.generation = source.commit_generation;

        Some(WallpaperRequest {
            request: Self {
                batch,
                target: target.id,
                tiles,
                bounds: scene.bounds,
                buffer: source.buffer_rect(),
            },
            source,
            image,
        })
    }

    fn build(self, lease: PixelLease, width: usize) -> Option<Built> {
        let start = stilra_sys::time::monotonic_ns();
        let bytes = snapshot(lease)?;
        let image = Image::new(&bytes, width, self.buffer, self.bounds);
        let repeated = image.repeated_rows(self.batch.source, &mut None);
        let grid = Grid::new(self.batch.key.radius);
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
                    self.batch.row_step,
                    repeated,
                    0..TILE,
                    self.batch.key.frost,
                    above,
                );
                tiles.push(self.batch.entry((x, y), pixels, halo, 0));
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
    live: bool,
}

struct Worker {
    thread: Background<()>,
    output: Arc<Mutex<Option<Built>>>,
}

#[derive(PartialEq, Eq)]
struct Retry {
    target: u32,
    source: u32,
}

#[derive(Default)]
pub(super) struct Prewarm {
    // Keep Vulkan's software fallback synchronous, including after device loss.
    pub(super) disabled: bool,
    worker: Option<Worker>,
    result: Option<Option<Built>>,
    pending: Option<Pending>,
    retry: Option<Retry>,
}

impl Prewarm {
    pub(super) fn start(&mut self, poll: &Poll, bounds: Rect) {
        let cols = (bounds.w + TILE - 1) / TILE;
        let rows = (bounds.h + TILE - 1) / TILE;

        if self.worker.is_none()
            && i64::from(cols) * i64::from(rows) >= i64::from(MIN_TILES)
            && let Ok(thread) = Background::new("blur")
            && poll.watch(thread.as_fd(), TOKEN).is_ok()
        {
            self.worker = Some(Worker {
                thread,
                output: Arc::default(),
            });
        }
    }

    fn queue(
        &mut self,
        request: Request,
        source: &Surface,
        area: Rect,
        live: bool,
    ) -> Option<bool> {
        let worker = self.worker.as_ref()?;

        if let Some(pending) = &mut self.pending {
            if pending.request.target != request.target
                || pending.request.batch.source != request.batch.source
            {
                return None;
            }

            pending.damage = pending.damage.union(area);
            pending.live |= live || pending.request.batch.generation != request.batch.generation;
            Some(pending.live)
        } else {
            let width = source.image_w as usize;
            let lease = source.pixels.lend();
            let output = Arc::clone(&worker.output);
            worker.thread.spawn(move || {
                let built = request.build(lease, width);
                *output.lock().unwrap() = built;
            });
            self.pending = Some(Pending {
                request,
                damage: area,
                live,
            });
            Some(live)
        }
    }

    pub(super) fn ready(&mut self, dirty: &mut Damage) {
        if let Some(worker) = &self.worker {
            let mut finished = Vec::new();
            worker.thread.finished(&mut finished);

            if !finished.is_empty() {
                self.result = Some(worker.output.lock().unwrap().take());
            }
        }

        if self.result.is_some()
            && let Some(pending) = &self.pending
        {
            dirty.add(pending.damage);
        }
    }

    pub(super) fn discard(&mut self) {
        if self.result.take().is_some() {
            self.pending = None;
        }
    }
}

impl Cache {
    pub(super) fn defer_wallpaper<'a>(
        &mut self,
        scene: Scene<'a>,
        surface: &Surface,
        area: Rect,
        invalidated: usize,
    ) -> Option<PendingBackdrop<'a>> {
        self.prewarm.worker.as_ref()?;

        let cold_float = surface.stack_root.is_some()
            && !self
                .warmed
                .contains(&(surface.id, surface.effects.blur, surface.effects.frost));

        if self.prewarm.pending.is_none()
            && self.prewarm.retry.is_none()
            && invalidated < MIN_TILES as usize
            && (!cold_float || invalidated != 0)
            && !self.tiles.is_empty()
        {
            return None;
        }

        let WallpaperRequest {
            request,
            source,
            image,
        } = Request::for_wallpaper(scene, surface, self.reduced)?;
        let live = invalidated >= MIN_TILES as usize
            || self.prewarm.retry
                == Some(Retry {
                    target: surface.id,
                    source: source.id,
                });
        if self.prewarm.pending.is_none() && !live && invalidated != 0 {
            return None;
        }

        let live = self.prewarm.queue(request, source, area, live)?;

        Some(if live {
            PendingBackdrop::Wallpaper(image)
        } else {
            PendingBackdrop::Desktop
        })
    }

    pub(super) fn publish_prewarm(&mut self, scene: Scene, trace: &mut Trace) {
        self.prewarm.retry = None;
        let Some(result) = self.prewarm.result.take() else {
            return;
        };

        if let Some(pending) = self.prewarm.pending.take()
            && scene.surfaces.iter().any(|source| {
                source.id == pending.request.batch.source
                    && source.commit_generation != pending.request.batch.generation
            })
        {
            self.prewarm.retry = Some(Retry {
                target: pending.request.target,
                source: pending.request.batch.source,
            });
        }

        let Some(built) = result else { return };
        let Some(surface) = scene
            .surfaces
            .iter()
            .find(|surface| surface.id == built.request.target)
        else {
            return;
        };

        if Request::for_wallpaper(scene, surface, self.reduced).map(|lookup| lookup.request)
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
            built.request.batch.key.radius,
            built.request.batch.key.frost,
        ));
        trace.push(Event::Number("blur-prewarm-ns", built.elapsed));
        trace.push(Event::Number("blur-tiles", count));
        trace.push(Event::Number("blur", surface.id.into()));
    }
}
