//! `bench-stress --startup` / `bench-startup`: app start to the first mapped frame, cold and warm.
//!
//! Every app starts in a private headless compositor with the standard config and wallpaper.
//! A cold launch uses a fresh session and XDG cache (and drops the page cache where permitted);
//! warm launches reuse them. Metrics: wall time, instructions (`perf stat`) or CPU time, and the
//! icon counters the apps log. With `--base BIN_DIR` both revisions run interleaved (ABBA).

mod apps;
mod breakdown;
mod phase;
mod report;
mod sample;
mod wm;

use super::{Duration, Instant, Path, PathBuf, Result, Session};
use crate::fixture_io::Scratch;
use apps::{APPS, App, Lane};
use sample::Run;
use std::process::ExitCode;

const USAGE: &str = "usage: bench-startup BIN_DIR [--base BIN_DIR] [--apps a,b] [--runs N] [--cold-runs N] [--json]";

struct Options {
    bin: PathBuf,
    base: Option<PathBuf>,
    apps: Vec<&'static App>,
    runs: usize,
    cold_runs: usize,
    /// Also wait for the scene dump after the mapped event and report the wm settle time.
    settle: bool,
    json: bool,
}

/// Every run of one app on one lane.
pub(super) struct Samples {
    cold: Vec<Run>,
    warm: Vec<Run>,
}

fn parse(args: &[String]) -> Result<Options> {
    let mut words = args.iter().filter(|word| word.as_str() != "--startup");
    let mut options = Options {
        bin: PathBuf::new(),
        base: None,
        apps: APPS.iter().collect(),
        runs: 5,
        cold_runs: 0,
        settle: false,
        json: false,
    };
    let mut positional = Vec::new();

    while let Some(word) = words.next() {
        let mut value = || {
            words
                .next()
                .cloned()
                .ok_or(format!("{word} needs a value\n{USAGE}"))
        };
        let count = |text: String| {
            text.parse()
                .ok()
                .filter(|n| *n > 0)
                .ok_or(format!("{word} takes a positive number"))
        };

        match word.as_str() {
            "--settle" => options.settle = true,
            "--base" => options.base = Some(value()?.into()),
            "--runs" => options.runs = count(value()?)?,
            "--cold-runs" => {
                options.cold_runs = value()?
                    .parse()
                    .map_err(|_| format!("{word} takes a number"))?
            }
            "--json" => options.json = true,
            "--apps" => {
                options.apps = value()?
                    .split(',')
                    .map(|name| {
                        APPS.iter()
                            .find(|app| app.name == name)
                            .ok_or(format!("unknown app {name}"))
                    })
                    .collect::<Result<_>>()?;
            }
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}\n{USAGE}")),
            _ => positional.push(word.clone()),
        }
    }

    let [bin] = positional.as_slice() else {
        return Err(USAGE.into());
    };

    options.bin = bin.into();

    Ok(options)
}

fn measure(app: &App, lanes: &mut [Lane], options: &Options) -> Result<Vec<Samples>> {
    let mut samples: Vec<Samples> = lanes
        .iter()
        .map(|_| Samples {
            cold: Vec::new(),
            warm: Vec::new(),
        })
        .collect();

    for round in 0..options.cold_runs {
        for index in order(lanes.len(), round) {
            samples[index].cold.push(lanes[index].run(app, true)?);
        }
    }

    // One unmeasured warm launch settles allocator and page-cache state.
    for lane in lanes.iter_mut() {
        lane.run(app, false)?;
    }

    for round in 0..options.runs {
        for index in order(lanes.len(), round) {
            samples[index].warm.push(lanes[index].run(app, false)?);
        }
    }

    Ok(samples)
}

/// Lane order of one round: ABBA across rounds.
fn order(lanes: usize, round: usize) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..lanes).collect();

    if round % 2 == 1 {
        indices.reverse();
    }

    indices
}

pub fn run(args: &[String]) -> ExitCode {
    crate::common::finish(body(args))
}

fn body(args: &[String]) -> Result<()> {
    let started = Instant::now();
    let options = parse(args)?;
    let scratch = Scratch::new("startup").map_err(|error| error.to_string())?;
    let config = apps::standard_config()?;
    let mut lanes = vec![Lane::new(
        "head",
        &options.bin,
        scratch.path(),
        &config,
        options.settle,
    )];

    if let Some(base) = &options.base {
        lanes.push(Lane::new(
            "base",
            base,
            scratch.path(),
            &config,
            options.settle,
        ));
    }

    let mut results = Vec::new();
    let mut failures = Vec::new();

    for app in &options.apps {
        match measure(app, &mut lanes, &options) {
            Ok(samples) => results.push((app.name, samples)),
            Err(error) => failures.push(format!("{}: {error}", app.name)),
        }
    }

    let labels: Vec<&str> = lanes.iter().map(|lane| lane.label.as_str()).collect();

    if options.json {
        println!("{}", report::json(&labels, &results));
    } else {
        println!("{}", report::table(&labels, &results, &options));
    }

    eprintln!("startup: {:.1} s", started.elapsed().as_secs_f64());

    failures
        .is_empty()
        .then_some(())
        .ok_or_else(|| failures.join("\n"))
}

#[cfg(test)]
mod tests;
