// Build independent tiles from one immutable, output-covering wallpaper buffer.
use super::*;
use crate::effects::{Scene, backdrop::Image};
use std::sync::OnceLock;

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
            || s.effects.opacity == 100
        {
            return 0;
        }
        let cols = (area.x + area.w - 1) / TILE - area.x / TILE + 1;
        let rows = (area.y + area.h - 1) / TILE - area.y / TILE + 1;
        let count = (i64::from(cols) * i64::from(rows)) as usize;
        if count < 64 || count > BYTE_LIMIT / (TILE_BYTES + size_of::<Entry>() + 4) {
            return 0;
        }
        let mut lower = scene
            .ordered()
            .take_while(|p| p.id != s.id)
            .filter(|p| p.rect.is_some());
        let Some(source) = lower.next() else { return 0 };
        if source.effects.blur != 0 || source.effects.frost != 0 || lower.next().is_some() {
            return 0;
        }
        let Some((id, image)) = Image::from_sources(&[source], scene.bounds, scene.bounds) else {
            return 0;
        };
        if image.repeated_rows(id, &mut self.repeated) {
            return 0;
        }

        static WORKERS: OnceLock<usize> = OnceLock::new();
        let workers = *WORKERS.get_or_init(|| {
            std::thread::available_parallelism()
                .map_or(1, |n| n.get())
                .min(12)
        });
        if workers < 2 {
            return 0;
        }
        let radius = s.effects.blur;
        let frost = s.effects.frost;
        let grid = Grid::new(radius);
        let step = if self.reduced && frost == 0 {
            grid.scale.min(TILE)
        } else {
            1
        };
        let start = wm_sys::time::monotonic_ns();
        let mut tiles: Vec<_> = (0..rows)
            .flat_map(|ty| {
                (0..cols).map(move |tx| {
                    (
                        (area.x / TILE + tx) * TILE,
                        (area.y / TILE + ty) * TILE,
                        None,
                    )
                })
            })
            .collect();
        let build = |tiles: &mut [(i32, i32, Option<Vec<Pixel>>)]| {
            for (x, y, pixels) in tiles {
                *pixels = Some(image.tile((*x, *y), &grid, step, false, frost, None));
            }
        };
        std::thread::scope(|scope| {
            let mut chunks = tiles.chunks_mut(count.div_ceil(workers));
            let first = chunks.next().unwrap();
            for chunk in chunks {
                // Leave this chunk to normal paint if the OS cannot start a worker.
                let _ = std::thread::Builder::new().spawn_scoped(scope, || build(chunk));
            }
            build(first);
        });
        let (signature, _) = scene.backdrop(s, scene.bounds);
        let halo = grid.halo();
        let elapsed = wm_sys::time::monotonic_ns() - start;
        self.build_ns = self.build_ns.saturating_add(elapsed);
        let mut built = 0;
        for (x, y, pixels) in tiles {
            let Some(pixels) = pixels else { continue };
            let key = Key {
                x,
                y,
                radius,
                frost,
                scene: signature,
                sole: false,
            };
            let entry = Entry {
                generation: 0,
                displaced: Default::default(),
                used: std::cell::Cell::new(self.access),
                build_ns: elapsed / count as u64,
                row_step: step,
                pixels,
                sources: vec![id],
                input: Rect::new(x - halo, y - halo, TILE + 2 * halo, TILE + 2 * halo),
            };
            self.retained += entry.bytes();
            self.tiles.insert(key, std::rc::Rc::new(entry));
            built += 1;
        }
        built
    }
}
