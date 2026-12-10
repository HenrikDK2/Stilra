//! `bench-idle`: idle budget of the headless wm (memory breakdown, CPU and wakeups); fails above
//! thresholds.
//!
//! Usage: bench-idle BIN_DIR [--only cases|desktop] [--seconds N] [--cases NAME,...]
//!                   [--scenarios NAME,...] [--modes sdr,hdr] [--runs N] [--window S]
//!                   [--write-limits] [--no-gate]
//!
//! Cases: renderer vulkan x {sdr,hdr} x {0,5 windows} x {profile on/off} and pointer motion.
//! Desktop scenarios (owner capture 20261209T082421, 5120x1440@120, scale 1.15; `idle_load`):
//! scale2-shm-2hz, scale2-shm-30hz, callback-loop, dmabuf-sampled, motion-1000hz, kms-frames,
//! animate, banner, desktop, then workspace-roundtrip and notification (own phases); the
//! scale2-*-4mb/argb/static variants only when named. Each runs `--runs` plain windows (gated
//! against scripts/bench/idle_limits.json) and one profiled window (never gated).
//! `--write-limits` writes new limits to .target/bench-idle/idle_limits.json for copying over the
//! source file; take them with STILRA_BENCH_PROFILE=release and >= 5 runs.

use crate::common::json::Json;
use crate::common::{Result, finish};
use crate::idle_cases::{CASES, label, measure as measure_case};
use crate::idle_describe as describe;
use crate::idle_extra::{EXTRA, Extra};
use crate::idle_report as report;
use crate::idle_run::{Deadline, Run, measure, profiles};
use crate::idle_scenarios::{OPT_IN, SCENARIOS, skipped};
use std::fs;
use std::path::Path;
use std::process::ExitCode;

struct Options {
    args: Vec<String>,
}

impl Options {
    fn value(&self, name: &str) -> Option<&str> {
        self.args
            .iter()
            .position(|a| a == name)
            .and_then(|i| self.args.get(i + 1))
            .map(String::as_str)
    }

    fn flag(&self, name: &str) -> bool {
        self.args.iter().any(|a| a == name)
    }

    fn number<T: std::str::FromStr>(&self, name: &str, default: T) -> Result<T> {
        self.value(name).map_or(Ok(default), |v| {
            v.parse().map_err(|_| format!("{name}: bad number {v}"))
        })
    }
}

pub fn run(args: &[String]) -> ExitCode {
    finish(body(args))
}

fn body(args: &[String]) -> Result<()> {
    let usage = concat!(
        "usage: bench-idle BIN_DIR [--only cases|desktop] [--seconds N] [--cases NAME,...] ",
        "[--scenarios NAME,...] [--modes sdr,hdr] [--runs N] [--window S] ",
        "[--write-limits] [--no-gate]"
    );
    let bin = Path::new(args.first().ok_or(usage)?)
        .canonicalize()
        .map_err(|e| e.to_string())?;

    // The runs set these for the wm themselves; a stray outer value would profile the plain runs.
    if ["STILRA_PROFILE", "WM_PROFILE"]
        .iter()
        .any(|v| std::env::var_os(v).is_some())
    {
        return Err(
            "bench-idle: unset STILRA_PROFILE and WM_PROFILE; the runs choose profiling themselves"
                .into(),
        );
    }

    let options = Options {
        args: args[1..].to_vec(),
    };

    let seconds: u64 = options.number("--seconds", 30)?;
    let only = options.value("--only");
    let mut failures = Vec::new();

    if only != Some("cases") {
        failures = desktop(&bin, &options)?;
    }

    if only != Some("desktop") {
        println!("| case | RSS MiB | PSS MiB | anon | shmem | CPU % | wakes/s |");
        println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: |");
        let wanted: Option<Vec<&str>> = options.value("--cases").map(|v| v.split(',').collect());

        for case in CASES {
            let name = label(case);

            if wanted.as_ref().is_some_and(|w| !w.contains(&name.as_str())) {
                continue;
            }

            let _deadline = Deadline::new(seconds + 60, &format!("bench-idle {name}"));
            let (lines, bad) = measure_case(&bin, case, seconds)?;
            println!("{}", lines.join("\n"));
            failures.extend(bad);
        }
    }

    if !options.flag("--no-gate") && !failures.is_empty() {
        println!("FAIL:\n{}", failures.join("\n"));

        return Err(String::new());
    }

    Ok(())
}

fn desktop(bin: &Path, options: &Options) -> Result<Vec<String>> {
    let gated: Vec<&str> = SCENARIOS
        .iter()
        .copied()
        .filter(|n| !OPT_IN.contains(n))
        .collect();
    let all: Vec<&str> = gated
        .into_iter()
        .chain(EXTRA.iter().map(|e| e.name))
        .collect();
    let names: Vec<String> = options.value("--scenarios").map_or_else(
        || all.iter().map(|s| (*s).to_owned()).collect(),
        |v| v.split(',').map(String::from).collect(),
    );
    let modes: Vec<&str> = options
        .value("--modes")
        .unwrap_or("sdr,hdr")
        .split(',')
        .collect();
    let runs: usize = options.number("--runs", 5)?;
    let window: f64 = options.number("--window", 6.0)?;
    // The cargo profile is the BIN_DIR name (`.target/<profile>`); limits are per profile.
    let profile = bin
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_owned();
    let limits = report::load_limits()?.get(&profile).clone();
    let (mut failures, mut entries, mut evidence, mut saved) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    println!("build profile: {profile}");
    println!("{}", report::header());

    for name in &names {
        if let Some(extra) = EXTRA.iter().find(|e| e.name == name) {
            extra_scenario(
                bin,
                extra,
                runs,
                window,
                &limits,
                (&mut failures, &mut entries, &mut evidence, &mut saved),
            )?;
            continue;
        }

        if let Some(reason) = skipped(name) {
            println!("| {name} | skipped: {reason} |");
            continue;
        }

        for mode in &modes {
            let label = format!("{name}/{mode}");
            let mut rows = Vec::new();

            for index in 0..=runs {
                let _deadline =
                    Deadline::new(window as u64 + 90, &format!("bench-idle {label} #{index}"));
                rows.push(measure(bin, name, mode, window, index == runs, false)?);
            }

            let mut plain: Vec<Run> = rows[..runs].to_vec();

            if name == "callback-loop" {
                let _deadline =
                    Deadline::new(window as u64 + 120, &format!("bench-idle {label} strace"));
                let traced = measure(bin, name, mode, window, false, true)?;
                describe::fill_syscalls(&mut plain, &traced);
                evidence.extend(describe::describe_syscalls(&label, &plain, &traced));
                rows.push(traced);
            }

            let profiled = rows[runs].clone();

            if name == "kms-frames" {
                describe::fill_fence(&mut plain, &profiled);
            }

            evidence.extend(describe::describe_fence(&label, &profiled));
            let source = describe::fill_pixels(&mut plain, &profiled);
            println!("{}", report::row(&label, &plain));
            evidence.push(format!("  {label} pixels PSS source: {source}"));
            evidence.extend(describe::describe(&label, &plain, &profiled));
            failures.extend(report::check(&label, &plain, &limits));
            entries.push((label.clone(), report::baseline(&plain)));
            saved.push((label, rows));
        }
    }

    println!("{}", evidence.join("\n"));
    fs::create_dir_all(profiles()).map_err(|e| e.to_string())?;
    fs::write(profiles().join("runs.json"), saved_json(&saved)).map_err(|e| e.to_string())?;

    if options.flag("--write-limits") {
        let count = entries.len();
        let target = report::write_limits(entries, &profiles(), &profile)?;
        println!(
            "wrote {count} limit rows to {}; copy it to {}",
            target.display(),
            report::limits_file().display()
        );

        return Ok(Vec::new());
    }

    Ok(failures)
}

type Sinks<'a> = (
    &'a mut Vec<String>,
    &'a mut Vec<(String, Json)>,
    &'a mut Vec<String>,
    &'a mut Vec<(String, Vec<Run>)>,
);

/// All modes of one extra scenario (own phases and tables), checked like the `Load` scenarios.
fn extra_scenario(
    bin: &Path,
    extra: &Extra,
    runs: usize,
    window: f64,
    limits: &Json,
    sinks: Sinks,
) -> Result<()> {
    let (failures, entries, evidence, saved) = sinks;
    println!("{}", extra.header);

    for mode in extra.modes {
        let label = format!("{}/{mode}", extra.name);
        let _deadline = Deadline::new(
            window as u64 * (runs as u64 + 1) + 120,
            &format!("bench-idle {label}"),
        );
        let (plain, profiled) = (extra.run)(
            bin,
            mode,
            runs,
            window,
            &profiles().join(format!("{}-{mode}", extra.name)),
        )?;
        println!("{}", (extra.table)(&label, &plain));
        evidence.extend((extra.evidence)(&label, &profiled));
        failures.extend(report::check(&label, &plain, limits));
        entries.push((label.clone(), report::baseline(&plain)));
        saved.push((label, plain.into_iter().chain([profiled]).collect()));
    }

    Ok(())
}

fn saved_json(saved: &[(String, Vec<Run>)]) -> String {
    let runs: Vec<String> = saved
        .iter()
        .map(|(label, rows)| {
            let rows: Vec<String> = rows
                .iter()
                .map(|run| {
                    let cells: Vec<String> = run
                        .metrics
                        .iter()
                        .map(|(k, v)| format!("\"{k}\": {v:?}"))
                        .collect();
                    format!("{{{}}}", cells.join(", "))
                })
                .collect();
            format!("\"{label}\": [{}]", rows.join(", "))
        })
        .collect();

    format!("{{{}}}\n", runs.join(", "))
}
