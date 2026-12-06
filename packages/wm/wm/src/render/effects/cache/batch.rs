// Build independent tiles from one immutable, output-covering wallpaper buffer.
use super::*;
use crate::effects::{Scene, backdrop::Image};

#[inline(never)]
pub(super) fn wallpaper_source<'a>(
    scene: Scene<'a>,
    target: &Surface,
) -> Option<(&'a Surface, Image<'a>)> {
    let mut lower = scene
        .ordered()
        .take_while(|surface| surface.id != target.id)
        .filter(|surface| surface.rect.is_some());
    let source = lower.next()?;

    if lower.next().is_some() || source.effects.blur != 0 || source.effects.frost != 0 {
        return None;
    }

    let (_, image) = Image::from_sources(&[source], scene.bounds, scene.bounds)?;
    Some((source, image))
}

pub(super) fn tile_range(area: Rect) -> Option<Rect> {
    let x = area.x / TILE;
    let y = area.y / TILE;
    let cols = (area.x + area.w - 1) / TILE - x + 1;
    let rows = (area.y + area.h - 1) / TILE - y + 1;
    let count = i64::from(cols) * i64::from(rows);

    (64..=(BYTE_LIMIT / (TILE_BYTES + size_of::<Entry>() + size_of::<(u32, Rect)>())) as i64)
        .contains(&count)
        .then_some(Rect::new(x, y, cols, rows))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct WallpaperTiles {
    pub(super) key: Key,
    pub(super) source: u32,
    pub(super) generation: u64,
    pub(super) row_step: i32,
    stable_quality: bool,
}

impl WallpaperTiles {
    #[inline(never)]
    pub(super) fn new(scene: Scene, target: &Surface, source: u32, compact: bool) -> Self {
        let (signature, _) = scene.backdrop(target, scene.bounds);
        let radius = target.effects.blur;
        let frost = target.effects.frost;

        let reduced_step = if frost == 0 {
            Grid::new(radius).scale.min(TILE)
        } else {
            1
        };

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
            source,
            generation: 0,
            row_step: if compact { reduced_step } else { 1 },
            stable_quality: compact || reduced_step == 1,
        }
    }

    #[inline(never)]
    pub(super) fn entry(
        &self,
        (x, y): (i32, i32),
        pixels: Vec<Pixel>,
        halo: i32,
        build_ns: u64,
    ) -> (Key, Entry) {
        let input = Rect::new(x - halo, y - halo, TILE + 2 * halo, TILE + 2 * halo);

        (
            Key { x, y, ..self.key },
            Entry {
                generation: self.generation,
                displaced: Default::default(),
                used: Default::default(),
                build_ns,
                row_step: self.row_step,
                stable_quality: self.stable_quality,
                pixels,
                sources: vec![(self.source, input)],
                input,
            },
        )
    }
}

impl Cache {
    pub(super) fn cold_wallpaper(
        &mut self,
        scene: Scene,
        s: &Surface,
        area: Rect,
        invalidated: usize,
    ) -> u64 {
        if invalidated != 0
            || !self.tiles.is_empty()
            || s.stack_root.is_some()
            || s.blur_limited()
            || s.full_opacity()
        {
            return 0;
        }

        let Some(range) = tile_range(area) else {
            return 0;
        };

        let Some((source, image)) = wallpaper_source(scene, s) else {
            return 0;
        };

        if image.repeated_rows(source.id, &mut self.repeated) {
            return 0;
        }

        let start = stilra_sys::time::monotonic_ns();
        let batch = WallpaperTiles::new(scene, s, source.id, self.reduced);
        let grid = Grid::new(batch.key.radius);
        let mut tiles: Vec<_> = (range.y..range.y + range.h)
            .flat_map(|ty| {
                (range.x..range.x + range.w).map(move |tx| (tx * TILE, ty * TILE, Vec::new()))
            })
            .collect();
        let build = |_: usize, tiles: &mut [(i32, i32, Vec<Pixel>)]| {
            for (x, y, pixels) in tiles {
                *pixels = image.tile(
                    (*x, *y),
                    &grid,
                    batch.row_step,
                    false,
                    0..TILE,
                    batch.key.frost,
                    None,
                );
            }
        };

        if let Some(pool) = scene.pixel_pool {
            pool.run_rows_mut(&mut tiles, range.w as usize, 1, build);
        } else {
            build(0, &mut tiles);
        }

        let halo = grid.halo();
        let elapsed = stilra_sys::time::monotonic_ns() - start;
        self.build_ns = self.build_ns.saturating_add(elapsed);
        let count = tiles.len() as u64;

        for (x, y, pixels) in tiles {
            let (key, entry) = batch.entry((x, y), pixels, halo, elapsed / count);
            entry.used.set(self.access);
            self.retained += entry.bytes();
            self.tiles.insert(key, std::rc::Rc::new(entry));
        }

        count
    }
}
