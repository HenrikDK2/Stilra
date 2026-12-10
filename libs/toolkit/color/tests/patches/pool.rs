use super::*;
use std::{fs, hint::black_box, time::Instant};

/// Converts one source row into one destination row.
type Kernel<'a> = &'a (dyn Fn(&[u32], &mut [u32]) + Sync);

/// Untimed runs before measuring, to warm caches and worker threads.
const WARMUP_RUNS: usize = 4;
const TIMED_RUNS: usize = 100;

/// Indices of the 50th and 99th percentile in sorted `TIMED_RUNS` samples.
const P50_INDEX: usize = TIMED_RUNS / 2 - 1;
const P99_INDEX: usize = TIMED_RUNS * 99 / 100 - 1;

/// Process-wide user plus system CPU time in milliseconds.
fn cpu_ms(ticks_per_sec: f64) -> f64 {
    // Linux exports process-wide user and system time in clock ticks.
    let stat = fs::read_to_string("/proc/self/stat").unwrap();
    let ticks: u64 = stat
        .rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .skip(11)
        .take(2)
        .map(|field| field.parse::<u64>().unwrap())
        .sum();

    ticks as f64 * 1000. / ticks_per_sec
}

/// One measured configuration: kernel, band height and worker count.
struct PoolCase<'a> {
    name: &'a str,
    kernel: Kernel<'a>,
    height: usize,
    threads: usize,
}

/// Prints p50 and p99 wall time and mean CPU time per frame as a Markdown row.
fn measure(case: &PoolCase<'_>, frame: &[u32], out: &mut [u32], ticks_per_sec: f64) {
    let pool = stilra_sys::pool::Pool::new(case.threads).unwrap();
    let rows = &mut out[..FRAME_WIDTH * case.height];
    let mut run = || {
        pool.run_rows_mut(rows, FRAME_WIDTH, 1, |first, band| {
            for (i, dst) in band.as_chunks_mut::<FRAME_WIDTH>().0.iter_mut().enumerate() {
                let at = (first + i) * FRAME_WIDTH;
                (case.kernel)(black_box(&frame[at..at + FRAME_WIDTH]), dst);
            }
        });
    };

    for _ in 0..WARMUP_RUNS {
        run();
    }

    let mut times = [0.; TIMED_RUNS];
    let cpu = cpu_ms(ticks_per_sec);

    for ms in &mut times {
        let start = Instant::now();
        run();
        *ms = start.elapsed().as_secs_f64() * 1000.;
    }

    let used = (cpu_ms(ticks_per_sec) - cpu) / times.len() as f64;
    times.sort_by(f64::total_cmp);
    println!(
        "| {} | {} | {} | {:.3} | {:.3} | {used:.2} |",
        case.name, case.height, case.threads, times[P50_INDEX], times[P99_INDEX]
    );
}

#[test]
#[ignore = "release-mode worker benchmark"]
fn pool_cost() {
    let ticks_per_sec: f64 = std::env::var("WM_BENCH_CLK_TCK").unwrap().parse().unwrap();
    let sdr = sdr_to_pq()
        .sdr_pq_rows()
        .unwrap()
        .with_kernel(stilra_sys_pixels::color::sdr);
    let hdr = hdr_to_pq()
        .rows()
        .with_kernel(stilra_sys_pixels::color_hdr::hdr);
    let frame: Vec<_> = (0..FRAME_WIDTH * FRAME_HEIGHT)
        .map(|i| (i as u32).wrapping_mul(PIXEL_HASH))
        .collect();
    let mut out = vec![0; frame.len()];

    let kernels: [(&str, Kernel<'_>); 2] = [
        ("dense SDR", &|s, d| sdr.xrgb2101010(s, d)),
        ("dense HDR", &|s, d| hdr.xrgb2101010(s, d, Input::Xrgb)),
    ];

    for (name, kernel) in kernels {
        for height in [2, 4, 8, 16, FRAME_HEIGHT] {
            for threads in [1, 2, 4, 8] {
                // Short bands only matter for SDR on one or two workers.
                if height != FRAME_HEIGHT && (name == "dense HDR" || threads > 2) {
                    continue;
                }

                let case = PoolCase {
                    name,
                    kernel,
                    height,
                    threads,
                };

                measure(&case, &frame, &mut out, ticks_per_sec);
            }
        }
    }
}
