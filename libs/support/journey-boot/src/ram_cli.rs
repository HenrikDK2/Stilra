//! `journey-boot ram [--pairs N] [--output FILE] [--greeter-only] BASE [CANDIDATE]`: the RAM
//! bench driver. BASE and CANDIDATE are binary directories built with the journey features
//! (`just bench-ram-snapshot DIR`); versions alternate order per pair as the Python did.
//! Prints each scenario's table, the NOT MEASURED list, and a mean/min/max summary over pairs.

use crate::host::Host;
use crate::ram::{RENDERERS, SIZES, Spec, measure};
use crate::ram_out::{NOT_MEASURED, Scenario, json, table};
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::PathBuf;

struct Args {
    pairs: usize,
    output: Option<PathBuf>,
    greeter_only: bool,
    versions: Vec<PathBuf>,
}

fn parse(arguments: &[String]) -> io::Result<Args> {
    let mut args = Args {
        pairs: 3,
        output: None,
        greeter_only: false,
        versions: Vec::new(),
    };

    let mut iter = arguments.iter();

    while let Some(argument) = iter.next() {
        match argument.as_str() {
            "--pairs" => {
                let value = iter.next().ok_or_else(|| io::Error::other("--pairs N"))?;
                args.pairs = value.parse().map_err(io::Error::other)?;
            }
            "--output" => {
                let value = iter
                    .next()
                    .ok_or_else(|| io::Error::other("--output FILE"))?;
                args.output = Some(value.into());
            }
            "--greeter-only" => args.greeter_only = true,
            directory => args.versions.push(directory.into()),
        }
    }

    Ok(args)
}

/// Settled (or active) total PSS in MiB of one phase.
fn phase_totals(scenario: &Scenario) -> Vec<(&'static str, f64)> {
    scenario
        .phases
        .iter()
        .map(|phase| {
            let rows = if phase.settled.is_empty() {
                &phase.active
            } else {
                &phase.settled
            };

            (
                phase.name,
                rows.iter().map(|row| row.pss).sum::<u64>() as f64 / 1024.0,
            )
        })
        .collect()
}

/// Mean, min and max of total PSS per (version, size, phase) over the pairs.
fn summary(done: &[Scenario]) -> String {
    let mut groups: BTreeMap<(String, String, usize, &str), Vec<f64>> = BTreeMap::new();

    for scenario in done {
        for (order, (phase, total)) in phase_totals(scenario).into_iter().enumerate() {
            let key = (
                scenario.version.clone(),
                format!("{} {}", scenario.size, scenario.renderer),
                order,
                phase,
            );
            groups.entry(key).or_default().push(total);
        }
    }

    let mut out = String::from("total PSS MiB over runs: mean [min .. max]\n");

    for ((version, size, _, phase), values) in &groups {
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        let low = values.iter().copied().fold(f64::MAX, f64::min);
        let high = values.iter().copied().fold(0.0, f64::max);
        out.push_str(&format!(
            "{version:<9} {size:<19} {phase:<14} {mean:7.1} [{low:7.1} .. {high:7.1}] n={}\n",
            values.len()
        ));
    }

    out
}

pub fn run(arguments: &[String]) -> io::Result<bool> {
    let args = parse(arguments)?;
    let mut host = Host::from_env(&std::env::current_dir()?)?;

    let versions: Vec<(String, PathBuf)> = match args.versions.as_slice() {
        [] => vec![(
            "base".into(),
            std::env::var_os("JOURNEY_RAM_BINARIES")
                .map_or_else(|| host.binaries.clone(), Into::into),
        )],
        [base] => vec![("base".into(), base.clone())],
        [base, candidate, ..] => vec![
            ("base".into(), base.clone()),
            ("candidate".into(), candidate.clone()),
        ],
    };

    let mut output = args
        .output
        .as_ref()
        .map(|path| OpenOptions::new().create_new(true).append(true).open(path))
        .transpose()?;
    let sizes: &[&str] = if args.greeter_only {
        &SIZES[..1]
    } else {
        SIZES
    };
    let mut done = Vec::new();
    let mut failures = 0;

    for pair in 1..=args.pairs {
        for (size, renderer) in sizes.iter().flat_map(|size| {
            RENDERERS
                .iter()
                .filter(|renderer| !args.greeter_only || **renderer == "vulkan")
                .map(move |renderer| (*size, *renderer))
        }) {
            let order: Vec<_> = if pair % 2 == 1 {
                versions.iter().collect()
            } else {
                versions.iter().rev().collect()
            };

            for (version, binaries) in order {
                host.binaries = std::fs::canonicalize(binaries)?;

                let spec = Spec {
                    pair,
                    size: size.into(),
                    renderer,
                    version: version.clone(),
                    greeter_only: args.greeter_only,
                };

                match measure(&host, &spec) {
                    Ok(scenario) => {
                        print!("{}", table(&scenario));

                        if let Some(file) = output.as_mut() {
                            writeln!(file, "{}", json(&scenario))?;
                        }

                        done.push(scenario);
                    }
                    Err(error) => {
                        failures += 1;
                        println!("{version} {size} {renderer} pair {pair} FAILED: {error}");
                    }
                }
            }
        }
    }

    println!("{}", summary(&done));
    println!("NOT MEASURED:");

    for item in NOT_MEASURED {
        println!("  {item}");
    }

    Ok(failures == 0)
}
