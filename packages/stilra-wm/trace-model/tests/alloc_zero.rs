//! Isolated process proving that recording compositor events allocates nothing.

mod support;

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_trace_model::Trace;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn recording_events_does_not_allocate() {
    let mut off = Trace::new(None, 0).unwrap();
    let mut on = Trace::new(Some("/dev/null".into()), 8192).unwrap();
    assert!(on.enabled() && !off.enabled());

    count_allocations(true);
    let before = allocation_totals();

    // Runs past the capacity too: a full trace drops events without growing.
    for sequence in 0..4096 {
        support::push(&mut off, sequence);
        support::push(&mut on, sequence);
    }

    let after = allocation_totals();
    count_allocations(false);
    assert_eq!(after, before);
}
