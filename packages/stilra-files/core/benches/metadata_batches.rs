//! Initial metadata scan of one big folder sorted by modification time: 512-entry batches,
//! each followed by the view's re-sort, as the app does (`files-sort-once` sorts only after
//! the last batch). Run with `just bench files-core metadata_batches`; the p99 batch time, the
//! longest UI-thread stall per batch, prints to stderr per arm.

use std::time::Instant;

use files_core::{Column, Entries, Kind, Sort};
use stilra_microbench::{Bench, black_box};

const BATCH: usize = 512;

fn listing(files: usize) -> Entries {
    let mut entries = Entries::default();
    for index in 0..files {
        entries
            .push(format!("file-{index:06}.txt").as_ref(), Kind::File)
            .expect("fixture entry");
    }
    entries
}

/// The scan: batch times in nanoseconds.
fn scan(entries: &mut Entries, sort: Sort) -> Vec<u64> {
    let ids: Vec<_> = entries.all().collect();
    entries.view(sort, true, "");
    let batches = ids.chunks(BATCH).len();
    // opt-switch: owner=lead since=2026-12-17
    let once = stilra_sys::opt!("files-sort-once");
    let mut times = Vec::with_capacity(batches);

    for (batch, chunk) in ids.chunks(BATCH).enumerate() {
        let start = Instant::now();
        for (position, id) in chunk.iter().enumerate() {
            let stamp = ((batch * BATCH + position) as u64).wrapping_mul(2_654_435_761) % 1_000_000;
            entries.set_metadata(*id, stamp, Some(stamp as i64));
        }
        if !once || batch + 1 == batches {
            entries.view(sort, true, "");
        }
        times.push(start.elapsed().as_nanos() as u64);
    }

    times
}

fn p99(mut times: Vec<u64>) -> u64 {
    times.sort_unstable();
    times[(times.len() * 99 / 100).min(times.len() - 1)]
}

fn main() {
    let mut bench = Bench::from_args();
    let sort = Sort {
        column: Column::Modified,
        descending: false,
        folders_first: true,
    };

    bench.run_switch("metadata_batches/100k", "files-sort-once", || {
        let mut entries = listing(100_000);
        black_box(scan(&mut entries, sort).len())
    });

    for on in [false, true] {
        let times =
            stilra_sys::opt::with_opt("files-sort-once", on, || scan(&mut listing(100_000), sort));
        eprintln!(
            "files-sort-once={on}: batch p99 {:.2} ms, max {:.2} ms",
            p99(times.clone()) as f64 / 1e6,
            times.iter().max().copied().unwrap_or(0) as f64 / 1e6
        );
    }
}
