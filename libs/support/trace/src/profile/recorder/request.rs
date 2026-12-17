//! What a recording was asked to do, and what it lost.
use super::{CONTROL, UNREGISTERED_DROPS, begin, session, visit_lanes};
use crate::profile::{heap, settings, settings::Settings};
use std::sync::{OnceLock, atomic::Ordering::Relaxed};

static SETTINGS: OnceLock<Settings> = OnceLock::new();

/// The settings of the process's first recording (defaults before any).
pub(super) fn requested() -> Settings {
    SETTINGS.get().copied().unwrap_or_default()
}

/// Start a fresh recording with `settings`. The first recording of the process fixes the ring
/// size and whether full lanes spill to disk; the heap sampler is re-armed by every start.
/// ```
/// stilra_trace::profile::start_with(stilra_trace::profile::Settings::default());
/// assert!(stilra_trace::profile::enabled());
/// ```
pub fn start_with(settings: Settings) {
    SETTINGS.get_or_init(|| settings);

    if let Some(kib) = settings::heap_kib(settings.heap_sample_kib) {
        heap::apply(kib);
    }

    begin();
}

/// Start a fresh recording with the default settings.
/// ```
/// stilra_trace::profile::start();
/// assert!(stilra_trace::profile::enabled());
/// ```
pub fn start() {
    start_with(Settings::default());
}

/// Events the running recording has lost: replaced in a full ring, dropped by a disk writer
/// that fell behind, or recorded by a thread with no lane.
pub fn lost_events() -> usize {
    let mut lost = UNREGISTERED_DROPS.load(Relaxed);
    visit_lanes(|lane| lost = lost.saturating_add(lane.overwritten));

    lost.saturating_add(session::capture::dropped_samples())
}

/// Monotonic start of the current (or last) recording; a dump cutoff at or before it covers
/// the whole recording.
pub fn started_ns() -> u64 {
    CONTROL.lock().unwrap().started_ns
}
