//! Transitive traversal from 6959b5638f084d85157af13ab49e156912a95fab.
//! It shares the corrected geometry/history front end and own-cache invalidation;
//! independent history/transition tests verify that correction. Only the original
//! traversal and its bounded damage/cache call order are the worklist oracle.
use wm_core::layout::Rect;
use wm_effects::History;
use wm_gpu_model::blur::BlurCaches;
use wm_gpu_paint::backdrop_rules::{expand, filtered};
use wm_gpu_scene::scene::visible;
use wm_scene::effects::animated::EffectsAnimatedSurface as _;
use wm_scene::effects::{EffectsSurface as _, GeometryMode, Grid, Scene};
use wm_scene::fill::FillState as _;
use wm_state::State;

#[derive(Default)]
pub struct Reference {
    history: History,
    pub changes: Vec<(u32, Rect)>,
    pub entries: usize,
}

impl Reference {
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
        if changes.is_empty() || !enabled || !scene.surfaces.iter().any(|s| filtered(enabled, s)) {
            changes.clear();
            self.entries = 0;
            return;
        }
        let mut next = 0;
        while let Some(&(source, area)) = changes.get(next) {
            next += 1;
            let mut open = vec![area];
            for above in scene.ordered().skip_while(|s| s.id != source).skip(1) {
                let Some(tile) = above.backdrop_extent().filter(|_| filtered(enabled, above))
                else {
                    if let Some(cover) =
                        wm_render::visibility::occluder(state, above, area, enabled)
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
                let sampled = above.blur_extent().map_or(area, |region| area.clip(region));
                if !visible(sampled) {
                    continue;
                }
                let reach =
                    expand(sampled, Grid::new(above.material.effects.blur).halo()).clip(tile);
                if visible(reach) {
                    state.dirty.add(reach);
                    caches.stale(above.id, reach);
                    changes.push((above.id, reach));
                }
            }
        }
        self.entries = changes.len();
        changes.clear();
    }
}
