//! Isolated process proving the per-event pointer helpers allocate nothing.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_seat_model::{
    coalesce::{self, Coalesce},
    fixed_axis::FixedAxis,
    gestures::Travel,
};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn pointer_helpers_do_not_allocate() {
    let mut state = Coalesce::default();
    let mut travel = Travel {
        distance: 0.0,
        velocity: 0.0,
        at: 0,
    };
    let mut event = |time: u64| {
        let interval = coalesce::interval(6_944_444);
        assert!(coalesce::due(state.has_held(), 0, interval, interval));
        state.sent_at(time);
        state.note_client_event();
        assert!(state.held_since().is_none());
        assert!(state.take_client_events_queued());
        state.clear_coalesced_in_place();
        assert!(!state.take_coalesced_in_place());
        state.invalidate_hit_cache();
        assert_eq!(FixedAxis::X(7).point(1, 2), (7, 2));
        travel.update(4.0, time);
        assert!(!travel.commits(time) || travel.distance >= 24.0);
    };

    let before = allocation_totals();
    count_allocations(true);
    (1..=100).for_each(|step| event(step * 1_000));
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
