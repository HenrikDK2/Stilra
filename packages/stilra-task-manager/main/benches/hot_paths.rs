//! Microbenchmarks for task-manager hot paths: procfs parsing, series projection,
//! sparkline trend updates, and table/graph frame painting.
//! Run with `cargo bench -p stilra-task-manager --bench hot_paths -- --counters`.

use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_task_manager::bench_api::{
    CpusBench, DashboardBench, PaintBench, SparklineBench, parse_io, parse_meminfo, parse_stat,
    parse_status,
};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const FONT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../libs/toolkit/font/tests/fixtures/NotoSans.ttf"
);

const STAT_LINE: &str = "4218 (Web Content (1)) S 1200 1200 1200 0 -1 4194304 12840 0 12 0 48210 9120 0 0 20 0 18 0 982341 4294967296 32018 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 4 0 0 0 0 0";

const STATUS_TEXT: &str = "\
Name:\tWeb Content
Umask:\t0022
State:\tS (sleeping)
Tgid:\t4218
Ngid:\t0
Pid:\t4218
PPid:\t1200
TracerPid:\t0
Uid:\t1000\t1000\t1000\t1000
Gid:\t100\t100\t100\t100
FDSize:\t256
Groups:\t100
VmPeak:\t4201024 kB
VmSize:\t4100224 kB
VmLck:\t0 kB
VmPin:\t0 kB
VmHWM:\t512000 kB
VmRSS:\t384512 kB
RssAnon:\t280000 kB
RssFile:\t92000 kB
RssShmem:\t12512 kB
Threads:\t18
";

const IO_TEXT: &str = "\
rchar: 981234120
wchar: 120984120
syscr: 412094
syscw: 98123
read_bytes: 512004096
write_bytes: 67108864
cancelled_write_bytes: 0
";

const MEMINFO_TEXT: &str = "\
MemTotal:       32841200 kB
MemFree:         4120940 kB
MemAvailable:   19420120 kB
Buffers:          812040 kB
Cached:         12401200 kB
SwapCached:         4096 kB
Active:         14120000 kB
Inactive:        9120400 kB
Active(anon):    8120000 kB
Inactive(anon):  1020000 kB
Active(file):    6000000 kB
Inactive(file):  8100400 kB
Unevictable:       32768 kB
Mlocked:           32768 kB
SwapTotal:       8388608 kB
SwapFree:        7812096 kB
Dirty:              4096 kB
Writeback:             0 kB
AnonPages:       9120000 kB
Mapped:          2401200 kB
Shmem:            612000 kB
KReclaimable:    1204000 kB
Slab:            1804000 kB
SReclaimable:    1204000 kB
SUnreclaim:       600000 kB
KernelStack:       32000 kB
PageTables:       128000 kB
";

fn sample_proc_stat() -> Vec<u8> {
    use std::fmt::Write as _;
    let mut s = String::from("cpu  482100 1200 91200 9821000 14200 0 8400 120 0 0\n");
    for i in 0..16 {
        let _ = writeln!(
            s,
            "cpu{i} {} 75 {} {} 880 0 520 8 0 0",
            30_000 + i * 111,
            5_700 + i * 37,
            610_000 + i * 409
        );
    }

    s.push_str("intr 98123456 0 12 45 0 0 0 0 1 2 3 4 5\n");
    s.push_str("ctxt 182934120\n");
    s.push_str("btime 1700000000\n");
    s.into_bytes()
}

fn main() {
    let mut bench = Bench::from_args();

    bench.run("metrics/parse_stat", || black_box(parse_stat(STAT_LINE)));
    bench.run("metrics/parse_status", || {
        black_box(parse_status(STATUS_TEXT))
    });
    bench.run("metrics/parse_io", || black_box(parse_io(IO_TEXT)));
    bench.run("metrics/parse_meminfo", || {
        black_box(parse_meminfo(MEMINFO_TEXT))
    });

    let proc_stat = sample_proc_stat();
    let mut cpus_bench = CpusBench::new();
    let _ = cpus_bench.parse(&proc_stat);
    bench.run("metrics/parse_cpus_16", || {
        black_box(cpus_bench.parse(&proc_stat))
    });

    let dash = DashboardBench::new(60, 16);
    bench.run("series/dashboard_cpu_60x16", || {
        black_box(dash.project_cpu())
    });

    let mut spark = SparklineBench::new(60);
    bench.run("series/sparkline_update_60", || black_box(spark.step()));

    let mut table_paint = PaintBench::new(FONT, 80, 60);
    // Warm up font glyph cache and shape buffers.
    for _ in 0..4 {
        let _ = table_paint.paint_frame();
    }

    bench.run("paint/table_frame_80", || {
        black_box(table_paint.paint_frame())
    });

    let mut graph_paint = PaintBench::new(FONT, 80, 60);
    graph_paint.set_performance_tab(true);
    for _ in 0..4 {
        let _ = graph_paint.paint_frame();
    }

    bench.run("paint/graph_frame_60", || {
        black_box(graph_paint.paint_frame())
    });
}
