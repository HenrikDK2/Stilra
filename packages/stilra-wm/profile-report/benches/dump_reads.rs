//! Loop-side wall time of a profile dump's kernel reads beside a gauge walk, in a process with
//! a compositor-like mapping count. Run with `just bench wm-profile-report dump --head-only`.

use std::hint::black_box;

use stilra_microbench::Bench;
use wm_profile_report::memory::observe;

/// Pages named in alternation, so every other page is its own mapping (about 2x VMAs).
const NAMED_PAGES: usize = 1500;
const PAGE: usize = 4096;

/// Stand-in for the gauge walk: a few hundred microseconds of loop-thread work.
fn gauges(rows: &[u64]) -> u64 {
    rows.iter()
        .fold(0u64, |sum, row| sum.wrapping_mul(31).wrapping_add(*row))
}

fn main() {
    let mut bench = Bench::from_args();

    // Large enough for glibc to mmap it; touched so every mapping is resident.
    let mut pages = vec![1u8; (2 * NAMED_PAGES + 2) * PAGE];
    let base = pages.as_mut_ptr().addr().next_multiple_of(PAGE);
    for index in 0..NAMED_PAGES {
        let page = std::ptr::without_provenance::<std::ffi::c_void>(base + 2 * index * PAGE);
        stilra_sys::vma::name(page, PAGE, c"stilra:bench");
    }
    // Page-table walks scale with resident pages: hold a compositor-like 384 MiB resident.
    let resident = vec![1u8; 384 << 20];
    let rows: Vec<u64> = (0..200_000).collect();

    bench.run_switch("dump/rollup-from-smaps", "dump-rollup-from-smaps", || {
        observe(|| gauges(black_box(&rows)))
    });
    black_box((&pages, &resident));
}
