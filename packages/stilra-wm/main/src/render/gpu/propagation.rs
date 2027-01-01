//! Damage that reaches filtered surfaces through their blurred backdrops.
use super::effects::BlurCaches;
use super::effects::expand;
use super::effects::filtered;
use super::scene::visible;
use crate::effects::GeometryMode;
use crate::effects::Grid;
use crate::effects::History;
use crate::effects::Scene;
use crate::render::effects::EffectsSurface as _;
use crate::render::effects::animated::EffectsAnimatedSurface as _;
use crate::render::fill::FillState as _;
use crate::state::State;
use crate::state::Surface;
use crate::state::access::AccessState as _;
use std::collections::HashSet;
use wm_core::layout::Rect;

#[cfg(feature = "unit-tests")]
mod reference;
#[cfg(feature = "unit-tests")]
mod tests;

/// `State` operations of this module.
pub(crate) trait PropagationStateOps {
    /// Spreads the damage of the desktop through the filtered surfaces above it, before each
    /// monitor gets its part: a backdrop shows what is beside the edge of its monitor too.
    fn spread_damage(&mut self);
}

impl PropagationStateOps for State {
    fn spread_damage(&mut self) {
        if let Some(mut gpu) = self.render.gpu.take() {
            gpu.propagation.apply(self, &mut gpu.caches);
            self.render.gpu = Some(gpu);
        }
    }
}

#[derive(Default)]
pub(super) struct Propagation {
    history: History,
    /// Output areas that changed under whatever lies above their surface.
    changes: Vec<(u32, Rect)>,
    /// Exact partial dependencies already scheduled, in the same scene stack.
    scheduled: HashSet<(u32, [i32; 4])>,
    open: Vec<Rect>,
    uncovered: Vec<Rect>,
    /// Sources whose complete current tile received dirty and stale coverage.
    full_tiles: Vec<u32>,
    /// Sorted source IDs with damage committed before an output placement exists.
    unplaced: Vec<u32>,
}

impl Propagation {
    /// Records the committed damage of `surface`.
    pub fn commit(&mut self, surface: &Surface) {
        if surface.rect.is_none() {
            if surface.damage.is_empty() {
                return;
            }
            if let Err(index) = self.unplaced.binary_search(&surface.id) {
                self.unplaced.insert(index, surface.id);
            }
            return;
        }

        crate::render::animated::project_damage(surface, |rect| {
            self.changes.push((surface.id, rect));
        });
    }

    /// Records a full-surface pixel change without reading pending commit damage.
    pub fn commit_full(&mut self, surface: &Surface) {
        if let Some(place) = crate::render::animated::Placement::of(surface) {
            let area = place.image.clip(place.content.clip(place.tile));
            if visible(area) {
                self.changes.push((surface.id, area));
            }
        } else if let Err(index) = self.unplaced.binary_search(&surface.id) {
            self.unplaced.insert(index, surface.id);
        }
    }

    /// Frames Vulkan does not compose (direct scanout, resized target) drop pending changes.
    pub fn clear(&mut self) {
        self.changes.clear();
        self.scheduled.clear();
        self.full_tiles.clear();
        self.unplaced.clear();
    }

    /// Destroyed sources cannot be revealed by a later composition.
    pub fn forget(&mut self, id: u32) {
        if let Ok(index) = self.unplaced.binary_search(&id) {
            self.unplaced.remove(index);
        }
    }

    fn resolve_unplaced(&mut self, state: &State, mode: GeometryMode) {
        if self.unplaced.is_empty() {
            return;
        }
        for surface in &state.surfaces {
            if self.unplaced.binary_search(&surface.id).is_err() {
                continue;
            }
            if let Some(geometry) = surface.effect_geometry(mode) {
                // Hidden damage has no output coordinates. Use the current
                // whole tile, including any still-visible animated placement.
                self.changes.push((surface.id, geometry.tile));
            }
        }
        self.unplaced.clear();
    }

    fn prepare_unplaced(&mut self, state: &State, mode: GeometryMode) -> Option<bool> {
        if self.unplaced.is_empty() {
            return None;
        }
        let enabled = state.render.effects_enabled;
        let needed = enabled
            && state
                .surfaces
                .iter()
                .any(|surface| filtered(enabled, surface));
        if needed {
            self.resolve_unplaced(state, mode);
        } else {
            // The composed no-filter frame prunes every backdrop cache.
            self.unplaced.clear();
        }
        Some(needed)
    }

    fn fully_covered(
        surfaces: &[Surface],
        enabled: bool,
        marked: usize,
        remaining: usize,
        count: &mut Option<usize>,
    ) -> bool {
        if let Some(total) = count {
            return marked == *total;
        }
        // Count only when enough work remains to pay for the surface scan.
        // This includes the derived event which would otherwise be appended.
        if remaining <= 1 || remaining + 1 < surfaces.len() {
            return false;
        }
        let total = count.get_or_insert_with(|| {
            surfaces
                .iter()
                .filter(|surface| filtered(enabled, surface))
                .count()
        });
        marked == *total
    }

    /// Adds each change, widened by the blur halo, to the filtered surfaces
    /// above it as damage and stale cache cells, and their own changes to
    /// the surfaces above them.
    pub fn apply(&mut self, state: &mut State, caches: &mut BlurCaches) {
        let enabled = state.render.effects_enabled;
        let geometry = if enabled {
            GeometryMode::Animated
        } else {
            GeometryMode::Layout
        };
        let pending_filters = self.prepare_unplaced(state, geometry);
        let scene = Scene {
            surfaces: &state.surfaces,
            model: &state.model,
            bounds: state.bounds(),
            background: state.desktop_pixel(),
        };

        let changes = &mut self.changes;

        self.history.update(
            scene.ordered().filter_map(|s| s.effect_geometry(geometry)),
            &mut state.dirty,
            |id, area, reordered| {
                if reordered {
                    caches.stale(id, area);
                }
                changes.push((id, area));
            },
        );

        // Geometry history also damages moved windows. Only filtered backdrops
        // need the per-change walks above those windows and client commits.
        if changes.is_empty()
            || !enabled
            || !pending_filters
                .unwrap_or_else(|| scene.surfaces.iter().any(|s| filtered(enabled, s)))
        {
            changes.clear();
            self.full_tiles.clear();
            return;
        }

        let scheduled = &mut self.scheduled;
        let mut next = 0;
        let mut filtered_count = None;

        'propagate: while let Some(&(source, area)) = changes.get(next) {
            next += 1;

            // Part of the change not yet hidden by an opaque surface between the source
            // and the filtered surface: backdrops show that surface, not what lies below.
            let open = &mut self.open;
            open.clear();
            open.push(area);

            for above in scene.ordered().skip_while(|s| s.id != source).skip(1) {
                let Some(tile) = above.backdrop_extent().filter(|_| filtered(enabled, above))
                else {
                    if let Some(cover) =
                        crate::render::visibility::occluder(state, above, area, enabled)
                    {
                        self.uncovered.clear();
                        self.uncovered
                            .extend(open.iter().flat_map(|piece| piece.subtract(cover)));
                        std::mem::swap(open, &mut self.uncovered);
                    }

                    if open.is_empty() {
                        break;
                    }

                    continue;
                };

                let Some(area) = open.iter().copied().reduce(Rect::union) else {
                    continue;
                };

                // Samples clamp into the blur region: changes beside it never reach it.
                let sampled = above.blur_extent().map_or(area, |region| area.clip(region));

                if !visible(sampled) {
                    continue;
                }

                let reach =
                    expand(sampled, Grid::new(above.material.effects.blur).halo()).clip(tile);

                if !visible(reach) {
                    continue;
                }

                state.dirty.add(reach);
                caches.stale(above.id, reach);
                if reach != tile {
                    if scheduled.insert(dependency(above.id, reach)) {
                        changes.push((above.id, reach));
                    }
                    continue;
                }
                // perf-ok: `full_tiles` holds the few surfaces covering one tile.
                if self.full_tiles.contains(&above.id) {
                    continue;
                }
                self.full_tiles.push(above.id);
                let remaining = changes.len() - next + 1;
                if Self::fully_covered(
                    scene.surfaces,
                    enabled,
                    self.full_tiles.len(),
                    remaining,
                    &mut filtered_count,
                ) {
                    // Every later reach is a subset of an already-covered
                    // fixed tile, so dirty/stale would both be no-ops.
                    break 'propagate;
                }
                changes.push((above.id, reach));
            }
        }

        changes.clear();
        scheduled.clear();
        self.full_tiles.clear();
    }
}

fn dependency(source: u32, area: Rect) -> (u32, [i32; 4]) {
    (source, [area.x, area.y, area.w, area.h])
}
