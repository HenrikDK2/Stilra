//! Per-surface GPU blur cache metadata, staleness tracking, and live-set syncing.
use super::{Backdrops, filtered};
#[cfg(feature = "unit-tests")]
use crate::render::fill::FillState as _;
use crate::{
    effects::{Backdrop, Scene},
    render::{effects::animated::EffectsAnimatedSurface as _, gpu::scene::visible},
    state::{State, Surface},
};
use std::collections::HashMap;
use wm_core::layout::Rect;

/// Stale rects kept per cache before they merge into their bounding box.
const STALE_LIMIT: usize = 16;
/// Bound the empty map retained between frames, even after a deep window stack.
pub(super) const BACKDROP_LIMIT: usize = 64;

/// What a cache's cells depend on besides the backdrop pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Key {
    /// Output area whose backdrop the cache holds.
    pub(super) area: Rect,
    /// Bounds that samples clamp into.
    pub(super) clamp: Rect,
    pub(super) radius: u16,
    pub(super) backdrop: Backdrop,
    pub(super) background: [u8; 4],
    pub(super) inactive_outline: stilra_color::Rgba,
    pub(super) hdr_params: Option<[u32; 14]>,
}

impl Key {
    #[cfg(feature = "unit-tests")]
    pub(super) fn for_surface(state: &State, surface: &Surface, bounds: Rect) -> Self {
        Self::for_surface_with(
            state,
            surface,
            bounds,
            state.desktop_pixel(),
            crate::render::gpu::hdr_scene::params_key(state),
        )
    }

    pub(super) fn for_surface_with(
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

pub(super) struct Entry {
    pub(super) key: Key,
    /// Output rects whose cells must be filtered again.
    pub(super) stale: Vec<Rect>,
}

/// Wm-side state of the per-surface GPU blur caches.
#[derive(Default)]
pub(in super::super) struct BlurCaches {
    pub(super) entries: HashMap<u32, Entry>,
    /// Indices into `state.surfaces` of live filtered surfaces in paint order.
    pub(super) ordered: Vec<usize>,
    /// Live filtered surface IDs in paint order from the last synced frame.
    pub(super) live: Vec<u32>,
    /// Sorted scratch IDs used only when pruning dead caches.
    pub(super) live_sorted: Vec<u32>,
    /// True once both `entries` and GPU caches were pruned against `live`.
    pub(super) live_synced: bool,
    pub(super) scratch: Option<Backdrops>,
}

impl BlurCaches {
    /// The frame owns this map until submission. Errors drop it in place.
    pub(super) fn take_backdrops(&mut self) -> Backdrops {
        self.scratch.take().unwrap_or_default()
    }

    /// PERF: vk-backdrop-reuse — keep buckets only. Blurred handles are
    /// frame-local. See pruned_backdrop_updates_keep_pixels_and_sampling_borders.
    pub(in super::super) fn recycle(&mut self, mut backdrops: Backdrops) {
        // opt-switch: owner=gpu since=2026-12-20
        if stilra_sys::opt!("vk-backdrop-reuse")
            && !self.live.is_empty()
            && (1..=BACKDROP_LIMIT).contains(&backdrops.capacity())
        {
            stilra_sys::opt_active!("vk-backdrop-reuse");
            backdrops.clear();
            self.scratch = Some(backdrops);
        }
    }

    /// Collects the paint-ordered filtered surface indices once per frame and
    /// prunes dead entries/GPU caches only when the live filtered set changes.
    pub(super) fn sync_live(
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

    /// Marks the cells under output `rect` of surface `id` stale.
    pub fn stale(&mut self, id: u32, rect: Rect) {
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };

        let rect = rect.clip(entry.key.area);

        if !visible(rect) || entry.stale.iter().any(|old| old.clip(rect) == rect) {
            return;
        }

        // A later broad update makes earlier contained updates redundant.
        entry.stale.retain(|old| old.clip(rect) != *old);
        entry.stale.push(rect);

        if entry.stale.len() > STALE_LIMIT {
            let bounds = entry.stale.iter().copied().reduce(Rect::union).unwrap();
            entry.stale.clear();
            entry.stale.push(bounds);
        }
    }

    /// Forgets every cache, so each one is filtered again in full. Changes
    /// on frames Vulkan does not compose do not reach the caches.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.ordered.clear();
        self.live.clear();
        self.live_sorted.clear();
        self.live_synced = false;
        self.scratch = None;
    }
}
