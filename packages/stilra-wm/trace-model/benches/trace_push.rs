//! Cost of recording one frame's compositor events, with tracing off and on.
//! Run with `cargo bench -p wm-trace-model --bench trace_push -- --counters`.

#[path = "../tests/support/mod.rs"]
mod support;

use stilra_microbench::{Bench, CountingAlloc, black_box};
use wm_trace_model::Trace;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

/// Events the enabled trace holds before the bench replaces it.
const CAPACITY: usize = 1 << 16;

fn recording() -> Trace {
    Trace::new(Some("/dev/null".into()), CAPACITY).unwrap()
}

fn main() {
    let mut bench = Bench::from_args();

    let mut off = Trace::new(None, 0).unwrap();
    let mut sequence = 0;
    bench.run("trace_push/disabled_5", || {
        sequence += 1;
        support::push(&mut off, black_box(sequence));
    });

    let mut on = recording();
    let mut sequence = 0;
    bench.run("trace_push/enabled_5", || {
        sequence += 1;

        if sequence % 8192 == 0 {
            on = recording();
        }

        support::push(&mut on, black_box(sequence));
    });
}
