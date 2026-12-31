//! Zero-allocation hot-path verification for task-manager procfs parsing,
//! sparkline trend updates, and warmed table/graph frame painting.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};
use stilra_task_manager::bench_api::{
    CpusBench, PaintBench, SparklineBench, parse_io, parse_meminfo, parse_stat, parse_status,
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
State:\tS (sleeping)
Pid:\t4218
Uid:\t1000\t1000\t1000\t1000
VmRSS:\t384512 kB
";

const IO_TEXT: &str = "\
rchar: 981234120
read_bytes: 512004096
write_bytes: 67108864
";

const MEMINFO_TEXT: &str = "\
MemTotal:       32841200 kB
MemFree:         4120940 kB
MemAvailable:   19420120 kB
Cached:         12401200 kB
SwapTotal:       8388608 kB
SwapFree:        7812096 kB
";

fn count_allocs(work: impl FnOnce()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();
    after - before
}

#[test]
fn procfs_sparkline_and_paint_hot_paths_allocate_zero() {
    let proc_stat = b"cpu  482100 1200 91200 9821000 14200 0 8400 120 0 0\n\
cpu0 30000 75 5700 610000 880 0 520 8 0 0\n\
cpu1 31000 75 5800 611000 880 0 520 8 0 0\n\
intr 98123456 0 12\n\
ctxt 182934120\n";
    let mut cpus = CpusBench::new();
    assert!(cpus.parse(proc_stat).is_some());

    let parse_allocs = count_allocs(|| {
        for _ in 0..64 {
            assert!(parse_stat(STAT_LINE).is_some());
            assert!(parse_status(STATUS_TEXT).is_some());
            assert!(parse_io(IO_TEXT).is_some());
            let (ram, swap, cached) = parse_meminfo(MEMINFO_TEXT);
            assert!(ram.is_some() && swap.is_some() && cached.is_some());
            assert!(cpus.parse(proc_stat).is_some());
        }
    });
    assert_eq!(
        parse_allocs, 0,
        "procfs/stat parsing hot path must allocate zero bytes, got {parse_allocs} allocs"
    );

    let mut spark = SparklineBench::new(60);
    let spark_allocs = count_allocs(|| {
        for _ in 0..64 {
            let _ = spark.step();
        }
    });
    assert_eq!(
        spark_allocs, 0,
        "sparkline trend update hot path must allocate zero bytes, got {spark_allocs} allocs"
    );

    let mut table = PaintBench::new(FONT, 80, 60);
    for _ in 0..4 {
        let _ = table.paint_frame();
    }

    let table_allocs = count_allocs(|| {
        for _ in 0..4 {
            let _ = table.paint_frame();
        }
    });
    assert_eq!(
        table_allocs, 0,
        "warmed table frame paint must allocate zero bytes, got {table_allocs} allocs"
    );

    let mut graph = PaintBench::new(FONT, 80, 60);
    graph.set_performance_tab(true);
    for _ in 0..4 {
        let _ = graph.paint_frame();
    }

    let graph_allocs = count_allocs(|| {
        for _ in 0..4 {
            let _ = graph.paint_frame();
        }
    });
    assert_eq!(
        graph_allocs, 0,
        "warmed graph frame paint must allocate zero bytes, got {graph_allocs} allocs"
    );
}
