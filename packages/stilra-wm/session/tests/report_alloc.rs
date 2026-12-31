//! The issue report must not allocate per log row.

use std::{fmt::Write as _, fs, path::Path, time::UNIX_EPOCH};
use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};
use wm_session::report::{Kind, Request, write};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

/// Allocations of one report over a log of `rows` distinct rows.
fn report_allocs(dir: &Path, rows: u32) -> u64 {
    let mut log = String::from("wall=1 mono_ns=1 pid=2 level=Info msg=starting\n");
    for row in 2..rows {
        writeln!(
            log,
            "wall={row} mono_ns={row} pid={row} level=Warn component=wm category=shm msg=slow"
        )
        .unwrap();
    }

    fs::write(dir.join("wm.log"), log).unwrap();
    let request = Request {
        kind: Kind::Manual,
        home: dir,
        logs: dir,
        config: dir,
        now: UNIX_EPOCH + std::time::Duration::from_secs(10_000),
        stamp: "alloc",
        live: "",
        recording: None,
    };
    let (before, _) = allocation_totals();
    count_allocations(true);
    let path = write(&request);
    count_allocations(false);
    let (after, _) = allocation_totals();
    fs::remove_file(path.unwrap()).unwrap();
    after - before
}

#[test]
fn ten_times_the_rows_adds_only_buffer_growth() {
    let dir = std::env::temp_dir().join(format!("stilra-report-alloc-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let small = report_allocs(&dir, 200);
    let large = report_allocs(&dir, 2_000);
    fs::remove_dir_all(dir).unwrap();
    assert!(large < small + 32, "{small} -> {large}");
}
