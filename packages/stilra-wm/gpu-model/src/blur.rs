//! Wm-side state of the per-surface GPU blur caches: what each cache was filtered from and
//! which of its cells are stale.
use std::collections::HashMap;
use stilra_sys_vulkan_canvas::Blurred;
use wm_core_api::layout::Rect;
use wm_gpu::visible;
use wm_surface_model::look::Backdrop;

/// Stale rects kept per cache before they merge into their bounding box.
const STALE_LIMIT: usize = 16;
/// Bound the empty map retained between frames, even after a deep window stack.
pub const BACKDROP_LIMIT: usize = 64;

/// Blurred backdrops of one frame, by surface id.
pub type Backdrops = HashMap<u32, Blurred>;

/// What a cache's cells depend on besides the backdrop pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// Output area whose backdrop the cache holds.
    pub area: Rect,
    /// Bounds that samples clamp into.
    pub clamp: Rect,
    pub radius: u16,
    pub backdrop: Backdrop,
    pub background: [u8; 4],
    pub inactive_outline: stilra_color::Rgba,
    pub hdr_params: Option<[u32; 14]>,
}

pub struct Entry {
    pub key: Key,
    /// Output rects whose cells must be filtered again.
    pub stale: Vec<Rect>,
}

/// The blur caches of one renderer.
#[derive(Default)]
pub struct BlurCaches {
    pub entries: HashMap<u32, Entry>,
    /// Indices into the surface stack of live filtered surfaces in paint order.
    pub ordered: Vec<usize>,
    /// Live filtered surface IDs in paint order from the last synced frame.
    pub live: Vec<u32>,
    /// Sorted scratch IDs used only when pruning dead caches.
    pub live_sorted: Vec<u32>,
    /// True once both `entries` and GPU caches were pruned against `live`.
    pub live_synced: bool,
    pub scratch: Option<Backdrops>,
}

impl BlurCaches {
    /// The frame owns this map until submission. Errors drop it in place.
    #[inline]
    pub fn take_backdrops(&mut self) -> Backdrops {
        self.scratch.take().unwrap_or_default()
    }

    /// PERF: vk-backdrop-reuse — keep buckets only. Blurred handles are
    /// frame-local. See pruned_backdrop_updates_keep_pixels_and_sampling_borders.
    #[inline]
    pub fn recycle(&mut self, mut backdrops: Backdrops) {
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

    /// Marks the cells under output `rect` of surface `id` stale.
    #[inline]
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
            let bounds = entry
                .stale
                .iter()
                .copied()
                .reduce(Rect::union)
                .unwrap_or(rect);
            entry.stale.clear();
            entry.stale.push(bounds);
        }
    }

    /// Forgets every cache, so each one is filtered again in full. Changes
    /// on frames Vulkan does not compose do not reach the caches.
    #[inline]
    pub fn clear(&mut self) {
        self.entries.clear();
        self.ordered.clear();
        self.live.clear();
        self.live_sorted.clear();
        self.live_synced = false;
        self.scratch = None;
    }
}
