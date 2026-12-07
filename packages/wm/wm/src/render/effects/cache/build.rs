// Builds backdrop tiles: samples the lower scene, filters it and stores the result.
use super::*;

impl Cache {
    pub(super) fn warm(
        &mut self,
        scene: crate::effects::Scene,
        s: &Surface,
        samples: &mut SampleCache,
    ) -> u64 {
        // Output coordinates keep this snapshot stationary while its owner moves.
        let cols = (scene.bounds.w + TILE - 1) / TILE;
        let rows = (scene.bounds.h + TILE - 1) / TILE;

        if i64::from(cols) * i64::from(rows) > (BYTE_LIMIT / TILE_BYTES) as i64 {
            return 0;
        }

        let mut built = 0;

        for ty in 0..rows {
            for tx in 0..cols {
                built += u64::from(self.tile(scene, s, tx * TILE, ty * TILE, samples).1);
            }
        }

        built
    }

    #[expect(clippy::too_many_lines, reason = "quality backlog: tile painting")]
    pub(super) fn tile(
        &mut self,
        scene: crate::effects::Scene,
        s: &Surface,
        x: i32,
        y: i32,
        samples: &mut SampleCache,
    ) -> (std::rc::Rc<Entry>, bool) {
        let grid = Grid::new(s.effects.blur);
        let halo = grid.halo();

        // A blur region clamps samples to its bounds: the tile needs only the
        // part under the region, and nothing beside the region.
        let limit = s.blur_bounds();
        let clamp = limit.map_or(scene.bounds, |bounds| bounds.clip(scene.bounds));
        let tile = Rect::new(x, y, TILE, TILE);

        let need = if limit.is_some() {
            tile.clip(clamp)
        } else {
            tile
        };
        let columns = need.x - x..need.x - x + need.w;
        let input = Rect::new(
            need.x - halo,
            need.y - halo,
            need.w + 2 * halo,
            need.h + 2 * halo,
        );

        let input = if limit.is_some() {
            input.clip(clamp)
        } else {
            input
        };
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
            limit: limit.map_or([0; 4], |_| [clamp.x, clamp.y, clamp.w, clamp.h]),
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
        let start = stilra_sys::time::monotonic_ns();
        let sources: Vec<_> = lower().collect();

        let reduced_step = if s.effects.frost == 0 {
            grid.scale.min(TILE)
        } else {
            1
        };

        let row_step = if self.reduced || s.stack_root.is_some() {
            reduced_step
        } else {
            1
        };

        let mut nested = HashMap::new();
        let direct = crate::effects::backdrop::Image::from_sources(&sources, input, clamp);

        let pixels = if sources.is_empty() {
            crate::effects::frost::finish(vec![scene.background; TILE as usize], s.effects.frost)
        } else if let Some((id, image)) = direct {
            let repeated = image.repeated_rows(id, &mut self.repeated);
            let above = self
                .tiles
                .get(&Key { y: y - TILE, ..key })
                .map(AsRef::as_ref);
            image.tile(
                (x, y),
                &grid,
                row_step,
                repeated,
                columns,
                s.effects.frost,
                above,
            )
        } else {
            let footprint = input.clip(clamp);
            let (bottom, upper) = sources.split_at(1);
            let base = crate::effects::backdrop::Image::from_sources(bottom, input, clamp)
                .map(|(_, image)| image);
            let mut layers: Vec<_> = if base.is_some() { upper } else { &sources }
                .iter()
                .map(|&surface| {
                    let source = Source::new(surface);
                    let covers = source.covers_filtered(footprint);
                    (surface, source, covers, RecentTiles::default())
                })
                .collect();
            let base = if let Some(((_, _, true, _), covered)) = layers.split_last()
                && covered.iter().all(|(_, source, _, _)| !source.filtered())
            {
                layers.drain(..layers.len() - 1);
                None
            } else {
                base
            };

            let pixels = grid.tile((x, y), row_step, false, columns, |sx, sy| {
                let sx = sx.clamp(clamp.x, clamp.x + clamp.w - 1);
                let sy = sy.clamp(clamp.y, clamp.y + clamp.h - 1);
                let mut out = base.as_ref().map_or(scene.background, |image| {
                    let [blue, green, red, _] = image.sample(sx, sy);
                    [blue, green, red, 255]
                });

                for (surface, source, covers, recent) in &mut layers {
                    if !*covers && !source.filters(sx, sy) {
                        source.sample(sx, sy, &mut out);
                        continue;
                    }

                    let (tx, ty) = (sx / TILE * TILE, sy / TILE * TILE);
                    let tile = recent.get((tx, ty), || {
                        let backdrop = nested
                            .entry((surface.id, tx, ty))
                            .or_insert_with(|| self.tile(scene, surface, tx, ty, samples).0)
                            .clone();
                        let blended = samples.blended(surface, source, (tx, ty), &backdrop);
                        SampledTile { backdrop, blended }
                    });
                    out = tile.sample(source, (tx, ty), (sx, sy));
                }

                out
            });
            crate::effects::frost::finish(pixels, s.effects.frost)
        };
        let mut dependencies: Vec<_> = sources.iter().map(|p| (p.id, input)).collect();
        let nested_quality_stable = nested.values().all(|tile| tile.stable_quality);
        let stable_quality = row_step == reduced_step && nested_quality_stable;
        let input = dependency_bounds(&mut dependencies, input, nested.values());

        let build_ns = stilra_sys::time::monotonic_ns() - start;
        self.build_ns = previous.saturating_add(build_ns);
        let entry = std::rc::Rc::new(Entry {
            used: std::cell::Cell::new(self.access),
            generation: sole.map_or(0, |p| p.commit_generation),
            displaced: std::cell::Cell::new(false),
            build_ns,
            row_step,
            stable_quality,
            pixels,
            sources: dependencies,
            input,
        });
        self.store(key, entry.clone());

        (entry, true)
    }

    pub(super) fn store(&mut self, key: Key, entry: std::rc::Rc<Entry>) {
        let bytes = entry.bytes();

        if bytes <= BYTE_LIMIT {
            if let Some(previous) = self.tiles.remove(&key) {
                self.retained -= previous.bytes();
            }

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
            self.tiles.insert(key, entry);
        }
    }
}

fn dependency_bounds<'a>(
    sources: &mut Vec<(u32, Rect)>,
    mut input: Rect,
    nested: impl Iterator<Item = &'a std::rc::Rc<Entry>>,
) -> Rect {
    // A lower tile reads its own backdrop. Its halo belongs only to those sources.
    for tile in nested {
        input = input.union(tile.input);

        for &(id, area) in &tile.sources {
            if let Some((_, existing)) = sources.iter_mut().find(|source| source.0 == id) {
                *existing = existing.union(area);
            } else {
                sources.push((id, area));
            }
        }
    }

    input
}

/// Neighboring filter taps can straddle a lower tile boundary in both axes.
#[derive(Default)]
struct RecentTiles {
    entries: [Option<((i32, i32), SampledTile)>; 4],
}

impl RecentTiles {
    fn get(&mut self, coords: (i32, i32), build: impl FnOnce() -> SampledTile) -> &SampledTile {
        let column = (coords.0 / TILE) & 1;
        let row = (coords.1 / TILE) & 1;
        let entry = &mut self.entries[(2 * row + column) as usize];

        if entry.as_ref().is_some_and(|(key, _)| *key != coords) {
            *entry = None;
        }

        &entry.get_or_insert_with(|| (coords, build())).1
    }
}
