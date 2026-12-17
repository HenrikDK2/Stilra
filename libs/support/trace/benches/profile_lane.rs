//! Profile lane storage and dump switches: record a burst, dump it deferred, switch off then on
//! (`just bench stilra-trace profile --head-only --counters`). Lane storage is an anonymous
//! mapping, so the heap counters show dump copies; `rss` lines show the mapped pages kept.

use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_sys::opt::with_opt;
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

/// Resident set size in KiB, from `/proc/self/statm`.
fn rss_kib() -> u64 {
    let statm = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    let pages: u64 = statm
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    pages * 4
}

fn main() {
    profile::register_control_thread(|name| name == "client-commit");
    let mut bench = Bench::from_args();

    for switch in ["profile-lane-packed", "profile-dump-freeze"] {
        let name = format!("record-dump/{switch}");
        // Both need the mapped store (`profile-lane-mmap`) to take effect.
        with_opt("profile-lane-mmap", true, || {
            bench.run_switch(
                &name,
                if switch == "profile-lane-packed" {
                    "profile-lane-packed"
                } else {
                    "profile-dump-freeze"
                },
                || {
                    profile::start();
                    burst();
                    let pending = profile::snapshot_deferred();
                    black_box(pending.finish());
                    profile::stop();
                },
            );
        });
    }

    for on in [false, true] {
        with_opt("profile-lane-mmap", true, || {
            with_opt("profile-lane-packed", on, || {
                profile::start();
                let before = rss_kib();
                burst();
                eprintln!(
                    "rss/profile-lane-packed={on}: +{} KiB for {EVENTS} events",
                    rss_kib().saturating_sub(before)
                );
                profile::stop();
            });
        });
    }
}
