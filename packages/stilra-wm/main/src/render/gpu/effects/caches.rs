//! What `State` contributes to the blur caches: each surface's key and the live set.
use super::filtered;
#[cfg(feature = "unit-tests")]
use crate::render::fill::FillState as _;
use crate::{
    effects::Scene,
    render::effects::animated::EffectsAnimatedSurface as _,
    state::{State, Surface},
};
use wm_core::layout::Rect;
pub(in super::super) use wm_gpu_model::blur::BlurCaches;
pub(super) use wm_gpu_model::blur::{Entry, Key};

pub(super) trait SurfaceKey {
    #[cfg(feature = "unit-tests")]
    fn for_surface(state: &State, surface: &Surface, bounds: Rect) -> Self;

    fn for_surface_with(
        state: &State,
        surface: &Surface,
        bounds: Rect,
        background: [u8; 4],
        hdr_params: Option<[u32; 14]>,
    ) -> Self;
}

impl SurfaceKey for Key {
    #[cfg(feature = "unit-tests")]
    fn for_surface(state: &State, surface: &Surface, bounds: Rect) -> Self {
        Self::for_surface_with(
            state,
            surface,
            bounds,
            state.desktop_pixel(),
            crate::render::gpu::hdr_scene::params_key(state),
        )
    }

    fn for_surface_with(
        state: &State,
        surface: &Surface,
        bounds: Rect,
        background: [u8; 4],
        hdr_params: Option<[u32; 14]>,
    ) -> Self {
        let clamp = surface
            .blur_extent()
            .map_or(bounds, |region| region.clip(bounds));
        let extent = surface.backdrop_extent().unwrap_or_default();

        Self {
            background,
            inactive_outline: state.style.theme.outline_inactive,
            hdr_params,
            area: extent.clip(clamp),
            clamp,
            radius: surface.material.effects.blur,
            backdrop: surface.material.backdrop,
        }
    }
}

pub(super) trait LiveCaches {
    /// Collects the paint-ordered filtered surface indices once per frame and
    /// prunes dead entries/GPU caches only when the live filtered set changes.
    fn sync_live(
        &mut self,
        state: &State,
        scene: Scene<'_>,
        retain_gpu: impl FnOnce(&[u32]),
    ) -> bool;
}

impl LiveCaches for BlurCaches {
    fn sync_live(
        &mut self,
        state: &State,
        scene: Scene<'_>,
        retain_gpu: impl FnOnce(&[u32]),
    ) -> bool {
        let enabled = state.render.effects_enabled;
        self.ordered.clear();
        // Walking the stack visits every layer and every floating root. A flat
        // scan can rule out all backdrops before we need the stack membership.
        if enabled && scene.surfaces.iter().any(|s| filtered(enabled, s)) {
            for index in scene.ordered_indices() {
                if filtered(enabled, &state.surfaces[index]) {
                    self.ordered.push(index);
                }
            }
        }

        let same_live = self.live_synced
            && self.ordered.len() == self.live.len()
            && self
                .ordered
                .iter()
                .zip(self.live.iter())
                .all(|(&index, &id)| state.surfaces[index].id == id);

        if !same_live {
            self.live.clear();
            self.live
                .extend(self.ordered.iter().map(|&index| state.surfaces[index].id));
            self.live_sorted.clear();
            self.live_sorted.extend_from_slice(&self.live);
            self.live_sorted.sort_unstable();
            let live = &self.live_sorted;
            self.entries.retain(|id, _| live.binary_search(id).is_ok());
            retain_gpu(live);
            self.live_synced = true;
        }

        !self.ordered.is_empty()
    }
}
