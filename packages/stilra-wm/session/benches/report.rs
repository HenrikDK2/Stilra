//! Microbenchmark for the issue report: log selection, projection and the zip.
//! Run with `cargo bench -p wm-session --bench report -- --counters`.

use std::{fmt::Write as _, fs, time::UNIX_EPOCH};
use stilra_microbench::{Bench, CountingAlloc, black_box};
use wm_session::report::{Kind, Request, write};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();
    let dir = std::env::temp_dir().join(format!("stilra-report-bench-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("bench directory");

    let mut rows = String::from("wall=1 mono_ns=1 pid=2 level=Info msg=starting\n");
    for row in 2..2000u32 {
        writeln!(
            rows,
            "wall={row} mono_ns={row} pid=2 level=Warn component=wm category=shm msg=slow"
        )
        .expect("row");
    }

    fs::write(dir.join("wm.log"), rows).expect("log");

    let request = Request {
        kind: Kind::Manual,
        home: &dir,
        logs: &dir,
        config: &dir,
        now: UNIX_EPOCH + std::time::Duration::from_secs(3000),
        stamp: "bench",
        live: "renderer: vulkan\nmonitor: A 1920x1080 @ 60.000 Hz, scale 1\n",
        recording: None,
    };
    bench.run("report/write_2000_rows", || {
        let path = write(black_box(&request)).expect("report");
        fs::remove_file(path).expect("remove report");
    });
    fs::remove_dir_all(dir).expect("remove bench directory");
}
