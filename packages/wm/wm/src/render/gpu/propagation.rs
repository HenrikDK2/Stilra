//! Damage that reaches filtered surfaces through their blurred backdrops.
use super::effects::{BlurCaches, expand, filtered};
use super::scene::visible;
use crate::effects::{GeometryMode, Grid, History, Scene};
use crate::state::{State, Surface};
use wm_core::layout::Rect;

#[cfg(test)]
mod reference;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Propagation {
    history: History,
    /// Output areas that changed under whatever lies above their surface.
    changes: Vec<(u32, Rect)>,
    /// Sources whose complete current tile was already queued by propagation.
    full_tiles: Vec<u32>,
}

impl Propagation {
    /// Records the committed damage of `surface`.
    pub fn commit(&mut self, surface: &Surface) {
        if surface.rect.is_none() {
            return;
        }

        let buffer = surface.buffer_rect();

        for r in surface.damage.iter() {
            let rect = Rect::new(
                buffer.x.saturating_add(r.x),
                buffer.y.saturating_add(r.y),
                r.w,
                r.h,
            );
            self.changes
                .push((surface.id, rect.clip(surface.content())));
        }
    }

    /// Frames Vulkan does not compose (direct scanout, resized target) drop pending changes.
    pub fn clear(&mut self) {
        self.changes.clear();
        self.full_tiles.clear();
    }

    /// Adds each change, widened by the blur halo, to the filtered surfaces
    /// above it as damage and stale cache cells, and their own changes to
    /// the surfaces above them.
    pub fn apply(&mut self, state: &mut State, caches: &mut BlurCaches) {
        let enabled = state.render.effects_enabled;
        let scene = Scene {
            surfaces: &state.surfaces,
            model: &state.model,
            bounds: state.bounds(),
            background: state.desktop_pixel(),
        };

        let changes = &mut self.changes;

        let geometry = if enabled {
            GeometryMode::Animated
        } else {
            GeometryMode::Layout
        };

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
        if changes.is_empty() || !enabled || !scene.surfaces.iter().any(|s| filtered(enabled, s)) {
            changes.clear();
            self.full_tiles.clear();
            return;
        }

        let mut next = 0;

        while let Some(&(source, area)) = changes.get(next) {
            next += 1;

            // Part of the change not yet hidden by an opaque surface between the source
            // and the filtered surface: backdrops show that surface, not what lies below.
            let mut open = vec![area];

            for above in scene.ordered().skip_while(|s| s.id != source).skip(1) {
                let Some(tile) = above.rect.filter(|_| filtered(enabled, above)) else {
                    if let Some(cover) =
                        crate::render::visibility::occluder(state, above, area, enabled)
                    {
                        open = open
                            .iter()
                            .flat_map(|piece| piece.subtract(cover))
                            .collect();
                    }

                    if open.is_empty() {
                        break;
                    }

                    continue;
                };

                let area = open.iter().copied().reduce(Rect::union).unwrap_or(area);

                // Samples clamp into the blur region: changes beside it never reach it.
                let sampled = above.blur_bounds().map_or(area, |region| area.clip(region));

                if !visible(sampled) {
                    continue;
                }

                let reach = expand(sampled, Grid::new(above.effects.blur).halo()).clip(tile);

                if visible(reach) {
                    state.dirty.add(reach);
                    caches.stale(above.id, reach);
                    // This source's tile stays fixed throughout apply. A prior
                    // full-tile event reaches the same descendants in the same
                    // order. Keep partial events and initial seeds unchanged.
                    let full_tile = reach == tile;
                    if full_tile && self.full_tiles.contains(&above.id) {
                        continue;
                    }
                    if full_tile {
                        self.full_tiles.push(above.id);
                    }
                    changes.push((above.id, reach));
                }
            }
        }

        changes.clear();
        self.full_tiles.clear();
    }
}
