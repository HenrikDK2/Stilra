//! Ring size figures reported with a capture.
use super::{CONTROL, enabled, visit_lanes};

/// Bytes the lanes may grow to, bytes allocated so far and bytes holding events.
pub(in crate::profile) fn ring_bytes() -> (usize, usize, usize) {
    if !enabled()
        && let Some(rings) = CONTROL.lock().unwrap().stopped_rings
    {
        return rings;
    }

    live_ring_bytes()
}

pub(super) fn live_ring_bytes() -> (usize, usize, usize) {
    let mut reserved = 0;
    let mut resident = 0;
    let mut occupied = 0;
    visit_lanes(|lane| {
        reserved += lane.cap * lane.samples.slot_bytes();
        resident += lane.resident_bytes();
        occupied += lane.occupied_bytes();
    });

    (reserved, resident, occupied)
}
