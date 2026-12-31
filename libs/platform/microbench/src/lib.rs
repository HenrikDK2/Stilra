//! Std-only microbenchmark harness for a crate's `benches/*.rs` targets (`harness = false`).
//!
//! ```no_run
//! use stilra_microbench::{Bench, black_box};
//!
//! fn main() {
//!     let mut bench = Bench::from_args();
//!     let input = vec![1u32; 4096];
//!     bench.run("sum/4096", || black_box(&input).iter().sum::<u32>());
//! }
//! ```
//!
//! Each benchmark warms up, calibrates an iteration count so one sample takes about
//! `--sample-ms`, then times `--samples` samples and reports nanoseconds per iteration.
//! `just bench` runs targets at the head (and, for plain `run` benchmarks, at a base revision);
//! run a target directly for a quick look: `cargo bench -p CRATE --bench NAME -- [FILTER]`.
//!
//! Two arms in one binary need no base build: [`Bench::run_pair`] times two functions and
//! `Bench::run_switch` (feature `switches`) one routine with a `stilra_sys::opt!` switch off and
//! on. `--counters` adds allocations, bytes, peak live bytes per call, voluntary context
//! switches and syscalls per iteration; install [`CountingAlloc`] as `#[global_allocator]` for
//! the allocation counts. `--pin CPUS` pins the process.
//!
//! Arguments: `[FILTER] [--exact] [--list] [--json] [--iters N] [--samples N]
//! [--sample-ms N] [--warmup-ms N] [--counters] [--pin CPUS]`. `--json` prints one line per
//! benchmark: `{"name":"…","iters":N,"ns":[ns per iteration, one per sample],"preempted":N}`,
//! plus `"counters"` with `--counters` and `"old"`, `"old_preempted"`, `"old_counters"` for the
//! first arm of a pair or switch (`--list` marks those `NAME<TAB>pair` or `NAME<TAB>switch:OPT`).

mod counters;
mod options;
mod stats;

use counters::{Meter, Reading, Series};
pub use options::{Options, UsageError};
pub use stats::{Summary, median, summary};
pub use std::hint::black_box;
use std::time::{Duration, Instant};
pub use stilra_sys::bench_host::CountingAlloc;

/// Runs the benchmarks of one target that match the command line.
pub struct Bench {
    options: Options,
    meter: Meter,
}

/// One timed batch: its duration and counters.
type Batch = (Duration, Reading);

impl Bench {
    /// Options from the process arguments; prints the usage and exits on a bad one.
    pub fn from_args() -> Bench {
        let args: Vec<String> = std::env::args().skip(1).collect();

        match Options::parse(&args) {
            Ok(options) => Bench::with_options(options),
            Err(error) => {
                eprintln!("{error}\n{}", options::USAGE);
                std::process::exit(2);
            }
        }
    }

    pub fn with_options(options: Options) -> Bench {
        if let Some(cpus) = &options.pin
            && let Err(error) = stilra_sys::bench_host::pin_to_cpus(cpus)
        {
            eprintln!("bench: cannot pin to {cpus:?}: {error}");
        }

        Bench {
            meter: Meter::new(options.counters),
            options,
        }
    }

    /// Time `routine` under `name` when the filter selects it. Return values pass through
    /// [`black_box`], so a routine only needs it on its inputs.
    pub fn run<T>(&mut self, name: &str, mut routine: impl FnMut() -> T) {
        if !self.options.selects(name) {
            return;
        }

        if self.options.list {
            println!("{name}");
            return;
        }

        let meter = &self.meter;
        let mut batch = |iters: u64| sample(&mut || drop(black_box(routine())), iters, meter);
        let iters = self
            .options
            .iters
            .unwrap_or_else(|| calibrate(&mut |iters| batch(iters).0, &self.options));

        if self.options.iters.is_some() {
            // A fixed count still warms caches and branch predictors once.
            batch(iters);
        }

        let (mut ns, mut series) = (Vec::new(), Series::default());

        for _ in 0..self.options.samples {
            let (elapsed, reading) = batch(iters);
            ns.push(per_iter(elapsed, iters));
            series.push(reading);
        }

        if self.options.json {
            println!(
                "{}",
                json_line(name, iters, &ns, &series.json("", meter.full()))
            );
        } else {
            let summary = summary(&ns);
            println!(
                "{name:<40} {:>12}  ±{:.1}%  ({} x {iters})",
                format_ns(summary.median),
                summary.spread * 100.0,
                ns.len()
            );

            if meter.full() {
                println!("  {}", series.text());
            }
        }
    }

    /// Time `old` against `new` under `name`, interleaved sample by sample in this process so
    /// drift cancels. Keep both versions in one binary (an `old_` copy, or `opt_pick!` arms): one
    /// incremental build of one target, no second source tree. Calibrates on `new`.
    pub fn run_pair<A, B>(
        &mut self,
        name: &str,
        mut old: impl FnMut() -> A,
        mut new: impl FnMut() -> B,
    ) {
        self.run_arms(name, "pair", ["old", "new"], |arm, iters, meter| {
            if arm == 0 {
                sample(&mut || drop(black_box(old())), iters, meter)
            } else {
                sample(&mut || drop(black_box(new())), iters, meter)
            }
        });
    }

    /// Time one `routine` with the `stilra_sys::opt!` switch `switch` forced off, then on, in this
    /// one build, interleaved like [`Bench::run_pair`]. The switch is forced on the calling thread
    /// only (`stilra_sys::opt::with_opt`), so work the routine hands to other threads follows
    /// `STILRA_OPT`. Panics on a name missing from the switch registry.
    #[cfg(feature = "switches")]
    pub fn run_switch<T>(
        &mut self,
        name: &str,
        switch: &'static str,
        mut routine: impl FnMut() -> T,
    ) {
        let tag = format!("switch:{switch}");

        self.run_arms(name, &tag, ["off", "on"], |arm, iters, meter| {
            stilra_sys::opt::with_opt(switch, arm == 1, || {
                sample(&mut || drop(black_box(routine())), iters, meter)
            })
        });
    }

    /// Both arms of one benchmark; `step(arm, iters, meter)` times a batch of arm 0 or 1.
    fn run_arms(
        &self,
        name: &str,
        tag: &str,
        labels: [&str; 2],
        mut step: impl FnMut(usize, u64, &Meter) -> Batch,
    ) {
        if !self.options.selects(name) {
            return;
        }

        if self.options.list {
            println!("{name}\t{tag}");
            return;
        }

        let meter = &self.meter;
        let iters = self
            .options
            .iters
            .unwrap_or_else(|| calibrate(&mut |iters| step(1, iters, meter).0, &self.options));
        step(0, iters, meter);
        step(1, iters, meter);
        let mut ns = [Vec::new(), Vec::new()];
        let mut series = [Series::default(), Series::default()];

        for sample in 0..self.options.samples {
            let order = if sample % 2 == 0 { [0, 1] } else { [1, 0] };

            for arm in order {
                let (elapsed, reading) = step(arm, iters, meter);
                ns[arm].push(per_iter(elapsed, iters));
                series[arm].push(reading);
            }
        }

        if self.options.json {
            let old: Vec<String> = ns[0].iter().map(|value| format!("{value:.3}")).collect();
            let extra = format!(
                "{}{}{}",
                series[1].json("", meter.full()),
                format_args!(",\"old\":[{}]", old.join(",")),
                series[0].json("old_", meter.full())
            );
            println!("{}", json_line(name, iters, &ns[1], &extra));
            return;
        }

        let (first, second) = (summary(&ns[0]), summary(&ns[1]));
        println!(
            "{name:<40} {} {:>10}  {} {:>10}  {:+.1}%  ({} x {iters})",
            labels[0],
            format_ns(first.median),
            labels[1],
            format_ns(second.median),
            (second.median / first.median - 1.0) * 100.0,
            ns[1].len()
        );

        if meter.full() {
            for (label, series) in labels.iter().zip(&series) {
                println!("  {label:<4} {}", series.text());
            }
        }
    }
}

fn per_iter(elapsed: Duration, iters: u64) -> f64 {
    elapsed.as_nanos() as f64 / iters as f64
}

/// Run `iters` iterations of `routine`, then one more call for its peak live bytes (counters on).
fn sample(routine: &mut impl FnMut(), iters: u64, meter: &Meter) -> Batch {
    let before = meter.snapshot();
    let start = Instant::now();

    for _ in 0..iters {
        routine();
    }

    let elapsed = start.elapsed();
    let after = meter.snapshot();
    let mut peak = 0;
    let mut vram = None;

    if meter.full() {
        stilra_sys::bench_host::reset_peak();
        stilra_sys::bench_host::reset_vram_peak();
        routine();
        peak = stilra_sys::bench_host::peak_bytes();
        vram = stilra_sys::bench_host::vram_peak_bytes();
    }

    let mut reading = meter.reading(before, after, iters, peak);
    reading.vram = vram.map(|bytes| bytes as f64);
    (elapsed, reading)
}

/// Warm up for `--warmup-ms`, doubling the batch, then size a batch to `--sample-ms`.
fn calibrate(batch: &mut impl FnMut(u64) -> Duration, options: &Options) -> u64 {
    let warmup = Instant::now();
    let mut iters = 1u64;
    let mut last = batch(iters);

    while warmup.elapsed() < options.warmup || last < options.sample / 8 {
        if last < options.sample {
            iters = iters.saturating_mul(2);
        }

        last = batch(iters);
    }

    let per_iter = last.as_secs_f64() / iters as f64;

    ((options.sample.as_secs_f64() / per_iter.max(1e-12)) as u64).max(1)
}

/// Nanoseconds with a readable unit: `850 ns`, `12.4 µs`, `3.21 ms`, `1.05 s`.
pub fn format_ns(ns: f64) -> String {
    let (value, unit) = match ns {
        n if n >= 1e9 => (n / 1e9, "s"),
        n if n >= 1e6 => (n / 1e6, "ms"),
        n if n >= 1e3 => (n / 1e3, "µs"),
        n => (n, "ns"),
    };
    let digits = if value >= 100.0 {
        0
    } else if value >= 10.0 {
        1
    } else {
        2
    };

    format!("{value:.digits$} {unit}")
}

/// `extra` is more JSON members, each starting with a comma.
fn json_line(name: &str, iters: u64, ns: &[f64], extra: &str) -> String {
    let escaped: String = name
        .chars()
        .flat_map(|c| match c {
            '"' | '\\' => vec!['\\', c],
            c if c.is_control() => format!("\\u{:04x}", c as u32).chars().collect(),
            c => vec![c],
        })
        .collect();
    let samples: Vec<String> = ns.iter().map(|value| format!("{value:.3}")).collect();

    format!(
        "{{\"name\":\"{escaped}\",\"iters\":{iters},\"ns\":[{}]{extra}}}",
        samples.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bench(args: &[&str]) -> Bench {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        Bench::with_options(Options::parse(&args).unwrap())
    }

    #[test]
    fn units_scale_with_magnitude() {
        assert_eq!(format_ns(850.0), "850 ns");
        assert_eq!(format_ns(12_400.0), "12.4 µs");
        assert_eq!(format_ns(3_210_000.0), "3.21 ms");
    }

    #[test]
    fn json_lines_escape_names() {
        assert_eq!(
            json_line("a\"b", 4, &[1.0, 2.5], ",\"preempted\":0"),
            r#"{"name":"a\"b","iters":4,"ns":[1.000,2.500],"preempted":0}"#
        );
    }

    #[test]
    fn pairs_report_both_sides_in_one_line() {
        let mut bench = bench(&["--iters", "2", "--samples", "2"]);
        let (mut old, mut new) = (0, 0);
        bench.run_pair("p", || old += 1, || new += 1);
        assert_eq!((old, new), (6, 6));
    }

    #[test]
    fn fixed_iterations_give_one_value_per_sample() {
        let mut bench = bench(&["--iters", "3", "--samples", "4"]);
        let mut calls = 0;
        bench.run("count", || calls += 1);
        // One warm-up batch, then four samples of three iterations.
        assert_eq!(calls, 15);
    }

    #[test]
    fn counters_add_one_peak_call_per_sample() {
        let mut bench = bench(&["--iters", "3", "--samples", "4", "--counters"]);
        let mut calls = 0;
        bench.run("count", || calls += 1);
        // The warm-up batch and four samples: three iterations and one peak call each.
        assert_eq!(calls, 5 * 4);
        stilra_sys::bench_host::count_allocations(false);
    }

    #[cfg(feature = "switches")]
    #[test]
    fn switch_arms_see_the_gate_off_then_on() {
        let mut bench = bench(&["--iters", "2", "--samples", "2"]);
        let seen = std::cell::RefCell::new(Vec::new());
        bench.run_switch("s", "motion-with-callbacks", || {
            seen.borrow_mut()
                .push(stilra_sys::opt!("motion-with-callbacks"));
        });
        let seen = seen.into_inner();
        // Per arm: one warm-up batch and two samples of two iterations.
        assert_eq!(seen.len(), 12);
        assert_eq!(seen.iter().filter(|on| **on).count(), 6);
        // Warm-up: off arm, then on arm.
        assert_eq!(seen[..4], [false, false, true, true]);
    }
}
