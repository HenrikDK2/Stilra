//! What the pointer keeps between events: a motion held back by coalescing, the
//! hit-test cache and the debounced hover focus. Sending and timing stay with the
//! compositor.

use std::cell::Cell;
use stilra_sys::event::Timer;
use wayland_server::protocol::wl_surface::WlSurface;
use wm_core_api::layout::Rect;

/// Bounds of the coalescing interval: never above 8 ms (a frame at 125 Hz), never
/// below 2 ms (the 500 Hz a fast output still draws).
pub const MIN_INTERVAL_NS: u64 = 2_000_000;
pub const MAX_INTERVAL_NS: u64 = 8_000_000;

#[derive(Default)]
pub struct Coalesce {
    pub held: Option<Held>,
    /// Monotonic time the last motion went out.
    pub sent_ns: u64,
    pub timer: Option<Timer>,
    pub armed: bool,
    /// True when the current event-loop turn updated a held motion in place.
    pub coalesced_in_place: bool,
    /// True when any non-coalesced client-event path (touch, tablet, scroll,
    /// button, key, gesture, idle resume) ran on the current turn.
    pub client_events_queued: bool,
    /// During client dispatch, the first pending absolute deadline, or zero if flushed.
    pub deferred: Option<u64>,
    /// O(1) pointer hit-test cache (`input/pointer/hit.rs`).
    pub hit_cache: HitCacheState,
    /// Debounced hover-focus state (`wm-compose`'s `pointer_follow.rs`).
    pub hover_focus: HoverFocusDebounce,
}

impl Coalesce {
    #[inline]
    pub fn clear_coalesced_in_place(&mut self) {
        self.coalesced_in_place = false;
        self.client_events_queued = false;
    }

    /// Whether a coalesced pointer motion is currently held waiting for delivery.
    #[inline]
    pub fn has_held(&self) -> bool {
        self.held.is_some()
    }

    /// The surface a motion is held for, and when the motion before it went out.
    #[inline]
    pub fn held_since(&self) -> Option<(WlSurface, u64)> {
        let held = self.held.as_ref()?;

        Some((held.surface.clone(), self.sent_ns))
    }

    /// Counts the interval of the next motion from `ns`.
    #[inline]
    pub fn sent_at(&mut self, ns: u64) {
        self.sent_ns = ns;
    }

    #[cfg(feature = "unit-tests")]
    pub fn last_sent(&self) -> u64 {
        self.sent_ns
    }

    #[inline]
    pub fn take_coalesced_in_place(&mut self) -> bool {
        std::mem::take(&mut self.coalesced_in_place)
    }

    #[inline]
    pub fn note_client_event(&mut self) {
        self.client_events_queued = true;
    }

    #[inline]
    pub fn take_client_events_queued(&mut self) -> bool {
        std::mem::take(&mut self.client_events_queued)
    }

    #[inline]
    pub fn invalidate_hit_cache(&self) {
        self.hit_cache.invalidate();
    }

    #[cfg(feature = "unit-tests")]
    pub fn set_coalesced_in_place_for_test(&mut self) {
        self.coalesced_in_place = true;
    }
}

pub struct Held {
    pub surface: WlSurface,
    pub time: u32,
    pub local: (f64, f64),
    pub dispatch_ns: u64,
}

/// Coalescing interval for a refresh period: half of it, within the bounds.
#[inline]
pub fn interval(refresh_period_ns: u64) -> u64 {
    (refresh_period_ns / 2).clamp(MIN_INTERVAL_NS, MAX_INTERVAL_NS)
}

/// Whether a motion at `now` goes out at once: nothing held and the interval since the
/// last motion passed.
#[inline]
pub fn due(held: bool, sent_ns: u64, now: u64, interval: u64) -> bool {
    !held && now.saturating_sub(sent_ns) >= interval
}

#[derive(Clone, Copy, Debug)]
pub struct HitCacheEntry {
    pub index: usize,
    pub surface_id: u32,
    pub surface_rect: Rect,
    pub valid_rect: Rect,
    pub surface_count: usize,
    pub locked: bool,
    pub generation: u64,
}

#[derive(Default)]
pub struct HitCacheState {
    pub generation: Cell<u64>,
    pub entry: Cell<Option<HitCacheEntry>>,
}

impl HitCacheState {
    #[inline]
    pub fn invalidate(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        self.entry.set(None);
    }
}

#[derive(Default)]
pub struct HoverFocusDebounce {
    pub pending: Option<u32>,
    pub deadline_ns: u64,
    pub timer: Option<Timer>,
    pub armed: bool,
}

#[cfg(test)]
mod tests;
