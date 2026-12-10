//! Timing harness: `BENCH_RUNS` (default 11) timed runs after one warm-up; prints the median.

use std::time::Instant;

fn proc_kb(field: &str) -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find_map(|l| l.strip_prefix(field))
        .and_then(|v| {
            v.trim_start_matches(':')
                .trim()
                .trim_end_matches(" kB")
                .parse()
                .ok()
        })
        .unwrap_or(0)
}

fn cpu_ms() -> u64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let fields: Vec<&str> = stat.rsplit(") ").next().unwrap_or("").split(' ').collect();
    let ticks: u64 =
        fields[11].parse::<u64>().unwrap_or(0) + fields[12].parse::<u64>().unwrap_or(0);
    ticks * 10
}

/// Whether `BENCH_CASE` selects this case; callers skip reading inputs of unselected cases.
pub fn wanted(name: &str) -> bool {
    std::env::var("BENCH_CASE").is_ok_and(|c| name.contains(&c))
        || std::env::var("BENCH_CASE").is_err()
}

/// `BENCH_CASE` keeps only cases whose name contains it (one case per process for memory).
pub fn run<T>(name: &str, mut work: impl FnMut() -> T) {
    if !wanted(name) {
        return;
    }
    let runs: usize = std::env::var("BENCH_RUNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(11);
    std::hint::black_box(work());
    let mut times: Vec<f64> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(work());
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    times.sort_by(f64::total_cmp);
    println!(
        "{name} runs={runs} median_ms={:.3} min_ms={:.3} max_ms={:.3} cpu_ms_per_run={:.1} peak_rss_kb={}",
        times[runs / 2],
        times[0],
        times[runs - 1],
        cpu_ms() as f64 / (runs + 1) as f64,
        proc_kb("VmHWM")
    );
}

pub fn pack_rgba(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|p| {
            u32::from(p[3]) << 24 | u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2])
        })
        .collect()
}

pub fn pack_rgb(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(3)
        .map(|p| 0xff00_0000 | u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]))
        .collect()
}

pub fn data(name: &str) -> Vec<u8> {
    let dir = std::env::var("BENCH_DATA").unwrap_or_else(|_| "../../.target/dep-bench/data".into());
    std::fs::read(format!("{dir}/{name}")).unwrap_or_else(|e| panic!("{dir}/{name}: {e}"))
}

pub fn text(name: &str) -> String {
    String::from_utf8(data(name)).expect("utf8")
}

/// Sample strings for text benches.
pub fn lines() -> Vec<String> {
    let words = "The quick brown fox jumps over the lazy dog Settings Network Bluetooth Volume 0123456789 Ärger über Öl";
    let words: Vec<&str> = words.split(' ').collect();
    (0..400)
        .map(|i| {
            (0..6)
                .map(|j| words[(i * 7 + j * 3) % words.len()])
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}
