//! Allocation ceilings on the hot paths of `stilra-profile`.
//!
//! One test: `CountingAlloc` counts for the whole process.

#[path = "../benches/fixtures.rs"]
mod fixtures;

use std::rc::Rc;

use stilra_json::{Value, parse};
use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn count_allocs(work: impl FnOnce()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();
    after - before
}

#[test]
fn hot_paths_stay_within_their_allocation_ceilings() {
    span_lookups();
    event_pushes();
    process_reads();
    trace_merge();
    memory_summary();
}

fn span_lookups() {
    // The sorted index is built once.
    let _ = stilra_profile::diag_stats::is_kind("event-handler");
    let lookups = count_allocs(|| {
        for name in fixtures::EVENT_NAMES {
            std::hint::black_box(stilra_profile::diag_stats::is_kind(name));
        }
    });
    assert_eq!(lookups, 0, "span lookup");
}

fn event_pushes() {
    let event = Rc::new(Value::Int(1));
    let mut events = stilra_profile::events::Events::default();

    // 1025 pushes leave a capacity of 2048.
    for _ in 0..1025 {
        events.push("surface-commit", Rc::clone(&event));
    }

    let pushes = count_allocs(|| {
        for _ in 0..1000 {
            events.push("surface-commit", Rc::clone(&event));
        }
    });
    assert_eq!(pushes, 0, "push to a known bucket");
}

fn process_reads() {
    let scratch = fixtures::Scratch::new("alloc-proc");
    fixtures::process(&scratch.0, 16);
    let stat = stilra_json::Dict::new();
    let mut row = Value::Null;
    let allocs = count_allocs(|| {
        row = stilra_profile::proc::read::details(&scratch.0, &stat);
    });
    // 2866 before the status lines were scanned in place.
    assert!(allocs <= 750, "16 threads: {allocs} allocations");

    let thread = &row["threads"].items()[0];
    assert_eq!(thread["voluntary"], Value::Int(1234));
    assert_eq!(thread["involuntary"], Value::Int(56));
    assert_eq!(thread["runqueue_ns"], Value::Int(789));
    assert_eq!(thread["started"], Value::Int(9000));
}

fn trace_merge() {
    let scratch = fixtures::Scratch::new("alloc-trace");
    fixtures::capture(&scratch.0, 2000, 1);
    let ticks = Value::Int(100);
    let capture = parse(br#"{"start_mono_ns":1000000000}"#).expect("capture");
    let kinds = std::collections::HashSet::new();
    let inputs = stilra_profile::trace::Inputs {
        samples: &[],
        ticks: &ticks,
        capture: &capture,
        analyzer_kinds: &kinds,
    };
    let mut file = std::fs::File::create(scratch.0.join("merged.out")).expect("target");
    let allocs = count_allocs(|| {
        stilra_profile::trace::merge(&scratch.0, &mut file, &inputs, None).expect("merge");
    });
    // Parsing each event allocates; bucketing must add next to nothing (27.4 per event).
    assert!(allocs <= 2000 * 28, "merge: {allocs} allocations");
}

fn memory_summary() {
    let samples = fixtures::rows(&fixtures::samples(20));
    let none = Value::List(Vec::new());
    let allocs = count_allocs(|| {
        std::hint::black_box(stilra_profile::memory::summarize(
            &samples,
            &[],
            &none,
            &none,
        ));
    });
    // 8 processes x 16 mappings x 20 samples = 2560 rows.
    assert!(allocs <= 2560 * 32, "memory summary: {allocs} allocations");
}
