//! Profile lane storage and dump: record a burst, dump it deferred
//! (`just bench stilra-trace profile --head-only --counters`). Lane storage is an anonymous
//! packed mapping, so the heap counters show dump copies; `rss` lines show the mapped pages kept.

use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_trace::profile;

/// Lets `--counters` count allocations.
#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

const EVENTS: usize = 200_000;

fn burst() {
    for index in 0..EVENTS {
        stilra_trace::instant!("client-commit", [index as u64, 1, 2, 3]);
    }
}

#[path = "profile_lane/rss.rs"]
mod rss;

fn main() {
    profile::register_control_thread(|name| name == "client-commit");
    let mut bench = Bench::from_args();

    bench.run("record-dump/packed-frozen", || {
        profile::start();
        burst();
        let pending = profile::snapshot_deferred();
        black_box(pending.finish());
        profile::stop();
    });

    profile::start();
    let before = rss::read();
    burst();
    eprintln!(
        "rss/packed: {} for {EVENTS} events",
        rss::delta(before, rss::read())
    );
    profile::stop();
}
