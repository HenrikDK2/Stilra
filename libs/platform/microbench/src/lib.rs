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
//! `just bench` runs two builds of the same targets side by side (`stilra-bench bench`); run a
//! target directly for a quick look: `cargo bench -p CRATE --bench NAME -- [FILTER]`.
//!
//! Arguments: `[FILTER] [--exact] [--list] [--json] [--iters N] [--samples N]
//! [--sample-ms N] [--warmup-ms N]`. `--json` prints one line per benchmark:
//! `{"name":"…","iters":N,"ns":[ns per iteration, one per sample]}`.

mod options;
mod stats;

pub use options::{Options, UsageError};
pub use stats::{Summary, median, summary};
pub use std::hint::black_box;
use std::time::{Duration, Instant};

/// Runs the benchmarks of one target that match the command line.
pub struct Bench {
    options: Options,
}

impl Bench {
    /// Options from the process arguments; prints the usage and exits on a bad one.
    pub fn from_args() -> Bench {
        let args: Vec<String> = std::env::args().skip(1).collect();

        match Options::parse(&args) {
            Ok(options) => Bench { options },
            Err(error) => {
                eprintln!("{error}\n{}", options::USAGE);
                std::process::exit(2);
            }
        }
    }

    pub fn with_options(options: Options) -> Bench {
        Bench { options }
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

        let mut batch = |iters: u64| {
            let start = Instant::now();

            for _ in 0..iters {
                black_box(routine());
            }

            start.elapsed()
        };
        let iters = self
            .options
            .iters
            .unwrap_or_else(|| calibrate(&mut batch, &self.options));

        if self.options.iters.is_some() {
            // A fixed count still warms caches and branch predictors once.
            batch(iters);
        }

        let ns: Vec<f64> = (0..self.options.samples)
            .map(|_| batch(iters).as_nanos() as f64 / iters as f64)
            .collect();

        if self.options.json {
            println!("{}", json_line(name, iters, &ns));
        } else {
            let summary = summary(&ns);
            println!(
                "{name:<40} {:>12}  ±{:.1}%  ({} x {iters})",
                format_ns(summary.median),
                summary.spread * 100.0,
                ns.len()
            );
        }
    }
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

fn json_line(name: &str, iters: u64, ns: &[f64]) -> String {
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
        "{{\"name\":\"{escaped}\",\"iters\":{iters},\"ns\":[{}]}}",
        samples.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_scale_with_magnitude() {
        assert_eq!(format_ns(850.0), "850 ns");
        assert_eq!(format_ns(12_400.0), "12.4 µs");
        assert_eq!(format_ns(3_210_000.0), "3.21 ms");
    }

    #[test]
    fn json_lines_escape_names() {
        assert_eq!(
            json_line("a\"b", 4, &[1.0, 2.5]),
            r#"{"name":"a\"b","iters":4,"ns":[1.000,2.500]}"#
        );
    }

    #[test]
    fn fixed_iterations_give_one_value_per_sample() {
        let options =
            Options::parse(&["--iters".into(), "3".into(), "--samples".into(), "4".into()]);
        let mut bench = Bench::with_options(options.unwrap());
        let mut calls = 0;
        bench.run("count", || calls += 1);
        // One warm-up batch, then four samples of three iterations.
        assert_eq!(calls, 15);
    }
}
