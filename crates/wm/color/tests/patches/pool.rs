use super::*;

#[test]
#[ignore = "release-mode worker benchmark"]
#[expect(
    clippy::items_after_statements,
    reason = "quality backlog: move local items"
)]
#[expect(
    clippy::excessive_nesting,
    reason = "quality backlog: flatten nested branches"
)]
fn pool_cost() {
    use std::{fs, hint::black_box, time::Instant};

    // Linux exports process-wide user and system time in clock ticks.
    let ticks_per_sec: f64 = std::env::var("WM_BENCH_CLK_TCK").unwrap().parse().unwrap();
    let cpu_ms = || {
        let stat = fs::read_to_string("/proc/self/stat").unwrap();
        let ticks: u64 = stat
            .rsplit_once(')')
            .unwrap()
            .1
            .split_whitespace()
            .skip(11)
            .take(2)
            .map(|s| s.parse::<u64>().unwrap())
            .sum();
        ticks as f64 * 1000. / ticks_per_sec
    };
    let dst = pq(600.);
    let sdr = Transform::new(&ColorDescription::default(), &dst, Options::default())
        .sdr_pq_rows()
        .unwrap()
        .with_kernel(wm_sys::color::sdr);
    let tone = Transform::new(&hdr(), &dst, Options::default());
    let hdr = tone.rows().with_kernel(wm_sys::color_hdr::hdr);
    let width = 5120;
    let frame: Vec<_> = (0..width * 1440)
        .map(|i| (i as u32).wrapping_mul(2654435761))
        .collect();
    let mut out = vec![0; frame.len()];
    type Kernel<'a> = &'a (dyn Fn(&[u32], &mut [u32]) + Sync);
    let kernels: [(&str, Kernel<'_>); 2] = [
        ("dense SDR", &|s, d| sdr.xrgb2101010(s, d)),
        ("dense HDR", &|s, d| hdr.xrgb2101010(s, d, Input::Xrgb)),
    ];
    for (name, kernel) in kernels {
        for height in [2, 4, 8, 16, 1440] {
            for threads in [1, 2, 4, 8] {
                if height != 1440 && (name == "dense HDR" || threads > 2) {
                    continue;
                }
                let pool = wm_sys::pool::Pool::new(threads).unwrap();
                let mut run = || {
                    pool.run_rows_mut(&mut out[..width * height], width, 1, |first, band| {
                        for (i, dst) in band.chunks_exact_mut(width).enumerate() {
                            let at = (first + i) * width;
                            kernel(black_box(&frame[at..at + width]), dst);
                        }
                    });
                };
                for _ in 0..4 {
                    run();
                }
                let mut times = [0.; 100];
                let cpu = cpu_ms();
                for ms in &mut times {
                    let start = Instant::now();
                    run();
                    *ms = start.elapsed().as_secs_f64() * 1000.;
                }
                let used = (cpu_ms() - cpu) / times.len() as f64;
                times.sort_by(f64::total_cmp);
                println!(
                    "| {name} | {height} | {threads} | {:.3} | {:.3} | {used:.2} |",
                    times[49], times[98]
                );
            }
        }
    }
}
