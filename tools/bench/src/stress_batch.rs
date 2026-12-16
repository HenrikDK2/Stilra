//! `stress-batch REF --switches a,b,c [--design pb|foldover|ofat] [--replicates N] [--auto-foldover] -- STRESS ARGS`:
//! screen several `opt!` switches in one batch on a build lane. Runs are randomized, each wave
//! adds an all-off center run, and every run passes `--opt MASK` to `bench-stress`.
//! `stress-batch --analyze RESULTS_DIR` redoes the report of a finished batch.

mod alias;
mod tier;
mod stats;
mod pair;
mod metrics;
mod cells;
mod batch;
mod adaptive;
mod analyze;
mod cause;
mod design;
mod failures;
mod foldover;
mod preflight;
mod report;

use crate::common::json::Json;
use crate::common::{Result, finish};
use design::Kind;
use std::fs;
use std::io::{BufRead, BufReader};
use std::process::{Command, ExitCode, Stdio};

const USAGE: &str = "usage: stilra-bench stress-batch REF --switches a,b,c [--design pb|foldover|ofat] [--replicates N] [--target-se PCT] [--max-runs N] [--max-minutes M] [--metric cpu-s|cpu-per-frame|cpu-per-commit|instructions] [--lane NAME] [--seed N] [--no-preflight] [-- STRESS_ARGS...] | --analyze RESULTS_DIR [--metric M]";

struct Options {
    reference: String,
    names: Vec<String>,
    kind: Kind,
    waves: Option<usize>,
    metric: String,
    lane: String,
    seed: u64,
    auto_foldover: bool,
    preflight: bool,
    target_se: f64,
    max_runs: usize,
    max_minutes: f64,
    stress_args: Vec<String>,
}

fn parse(args: &[String]) -> Result<Options> {
    let mut o = Options {
        reference: String::new(),
        names: Vec::new(),
        kind: Kind::Pb,
        waves: None,
        metric: "cpu-s".into(),
        lane: "batch".into(),
        seed: 1,
        auto_foldover: false,
        preflight: true,
        target_se: 3.0,
        max_runs: 64,
        max_minutes: 90.0,
        stress_args: Vec::new(),
    };
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let mut value = || {
            rest.next()
                .cloned()
                .ok_or(format!("{flag} needs a value\n{USAGE}"))
        };
        match flag.as_str() {
            "--switches" => {
                o.names = value()?
                    .split(',')
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
            "--design" => {
                o.kind = match value()?.as_str() {
                    "pb" => Kind::Pb,
                    "foldover" => Kind::Foldover,
                    "ofat" => Kind::Ofat,
                    other => return Err(format!("unknown design {other:?}\n{USAGE}")),
                };
            }
            "--replicates" => {
                o.waves = Some(value()?.parse().ok().filter(|n| *n > 0).ok_or(USAGE)?)
            }
            "--metric" => {
                o.metric = value()?;
                if !metrics::PRIMARY.iter().any(|(m, ..)| *m == o.metric) {
                    return Err(format!("unknown metric {:?}\n{USAGE}", o.metric));
                }
            }
            "--auto-foldover" => o.auto_foldover = true,
            "--no-preflight" => o.preflight = false,
            "--target-se" => {
                o.target_se = value()?.parse().ok().filter(|n| *n >= 0.0).ok_or(USAGE)?;
            }
            "--max-runs" => o.max_runs = value()?.parse().map_err(|_| USAGE)?,
            "--max-minutes" => {
                o.max_minutes = value()?.parse().ok().filter(|n| *n > 0.0).ok_or(USAGE)?;
            }
            "--lane" => o.lane = value()?,
            "--seed" => o.seed = value()?.parse().map_err(|_| USAGE)?,
            "--" => {
                o.stress_args = rest.cloned().collect();
                break;
            }
            _ if o.reference.is_empty() && !flag.starts_with("--") => o.reference.clone_from(flag),
            _ => return Err(format!("unexpected argument {flag:?}\n{USAGE}")),
        }
    }
    if o.reference.is_empty() || o.names.is_empty() {
        return Err(USAGE.into());
    }
    if o.stress_args.iter().any(|a| a == "--opt" || a == "--out") {
        return Err("the batch owns --opt and --out".into());
    }
    let args = &o.stress_args;
    let probe_only = args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--desktop-only" | "--focus-only" | "--hidden-workspace"
        )
    }) || args
        .windows(2)
        .any(|w| w[0] == "--only" && matches!(w[1].as_str(), "desktop" | "focus"));
    if probe_only {
        return Err("desktop, focus and hidden-workspace runs write only a coverage table: no CPU, lag, PSS or switch hits; use a mixed workload such as `-- --quick` or `--only panel`".into());
    }
    Ok(o)
}

fn strings(values: impl IntoIterator<Item = String>) -> Json {
    Json::Arr(values.into_iter().map(Json::Str).collect())
}

fn design_json(options: &Options, runs: &[design::Run]) -> Json {
    let kind = match options.kind {
        Kind::Pb => "pb",
        Kind::Foldover => "foldover",
        Kind::Ofat => "ofat",
    };
    let rows = runs.iter().map(design::run_json);
    Json::Obj(vec![
        ("design".into(), Json::Str(kind.into())),
        ("seed".into(), Json::Num(options.seed as f64)),
        ("metric".into(), Json::Str(options.metric.clone())),
        ("switches".into(), strings(options.names.clone())),
        ("runs".into(), Json::Arr(rows.collect())),
    ])
}

fn run_inner(args: &[String]) -> Result<()> {
    if args.first().is_some_and(|a| a == "--analyze") {
        let dir = args.get(1).ok_or(USAGE)?;
        let metric = args
            .iter()
            .position(|a| a == "--metric")
            .and_then(|i| args.get(i + 1));
        return report::write(std::path::Path::new(dir), metric.map(String::as_str));
    }
    let o = parse(args)?;
    // Owner rule: batches need at least 16 runs per design, so waves repeat the base rows.
    let rows = design::build(o.kind, o.names.len(), 1, o.seed)?.len() - 1;
    let waves = o.waves.unwrap_or_else(|| 16_usize.div_ceil(rows).max(1));
    let runs = design::build(o.kind, o.names.len(), waves, o.seed)?;
    if o.preflight {
        preflight(&o)?;
    }
    println!("stress-batch: {} runs on lane {}", runs.len(), o.lane);
    let (dir, mut status) = execute(&o, &runs)?;
    let mut used = runs.len();
    fs::write(dir.join("design.json"), design_json(&o, &runs).write())
        .map_err(|e| e.to_string())?;
    if o.auto_foldover && o.kind == Kind::Pb && status.success() {
        let found = report::aliases(&dir)?;
        if found.is_empty() {
            println!("auto-foldover: no aliased effects above noise; not needed");
        } else {
            println!(
                "auto-foldover: aliased ({}); running the mirror rows",
                found.join("; ")
            );
            let mirror = foldover::rows(&runs, o.seed);
            let (extra, second) = execute(&o, &mirror)?;
            foldover::merge(&dir, &extra, &mirror, runs.len())?;
            used += mirror.len();
            status = second;
        }
    }
    if o.target_se > 0.0 && status.success() {
        status = refine(&o, &dir, used)?;
    }
    report::write(&dir, None)?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "some runs failed ({status}); report covers the finished runs"
        ))
    }
}

/// Adaptive stage: ABBA blocks for switches within reach until resolved or the budget is spent.
fn refine(o: &Options, dir: &std::path::Path, mut used: usize) -> Result<std::process::ExitStatus> {
    let budget = adaptive::Budget {
        max_runs: o.max_runs,
        max_secs: o.max_minutes * 60.0,
    };
    let started = std::time::Instant::now();
    let mut status = None;
    for round in 0.. {
        let reach = report::in_reach(dir, o.target_se / 100.0)?;
        let picked = adaptive::plan(&reach, used, started.elapsed().as_secs_f64(), budget);
        if picked.is_empty() {
            let why = if reach.is_empty() {
                "all effects resolved"
            } else {
                "budget spent"
            };
            println!("adaptive: {why} after {round} rounds");
            break;
        }
        let names: Vec<&str> = picked.iter().map(|s| o.names[*s].as_str()).collect();
        println!(
            "adaptive: round {} ABBA blocks for {}",
            round + 1,
            names.join(", ")
        );
        let rows: Vec<design::Run> = picked
            .iter()
            .flat_map(|s| pair::abba(*s, round, o.names.len()))
            .collect();
        let (extra, run_status) = execute(o, &rows)?;
        foldover::append(dir, &extra, &rows, used)?;
        used += rows.len();
        let done = run_status.success();
        status = Some(run_status);
        if !done {
            break;
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    println!(
        "adaptive budget: {used} of {} runs, {:.0} of {:.0} s, target SE {}%",
        o.max_runs, elapsed, budget.max_secs, o.target_se
    );
    foldover::edit(dir, |fields| {
        fields.push((
            "budget".into(),
            Json::Obj(vec![
                ("target_se".into(), Json::Num(o.target_se / 100.0)),
                ("max_runs".into(), Json::Num(o.max_runs as f64)),
                ("elapsed_s".into(), Json::Num(elapsed)),
            ]),
        ));
    })?;
    match status {
        Some(s) => Ok(s),
        None => Command::new("true").status().map_err(|e| e.to_string()),
    }
}

/// Run the workloads through `bench-stress-ref`; the results directory and the exit status.
fn launch(
    options: &Options,
    workloads: Vec<Vec<String>>,
) -> Result<(std::path::PathBuf, std::process::ExitStatus)> {
    let scratch = std::path::Path::new(".target/stress-batch");
    fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    let file = scratch.join(format!("workloads-{}.json", std::process::id()));
    let text = Json::Arr(workloads.into_iter().map(strings).collect()).write();
    fs::write(&file, text).map_err(|e| e.to_string())?;
    let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .args([
            "bench-stress-ref",
            &options.reference,
            "--lane",
            &options.lane,
            "--profile",
            "bench-fast",
            "--runs",
            "1",
            "--workloads",
        ])
        .arg(&file)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut results = None;
    for line in BufReader::new(child.stdout.take().ok_or("no stdout")?)
        .lines()
        .map_while(|l| l.ok())
    {
        println!("{line}");
        if let Some(dir) = line.strip_prefix("stress: results ") {
            results = Some(dir.trim().to_owned());
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&file);
    let dir = results.ok_or("bench-stress-ref reported no results directory")?;
    Ok((dir.into(), status))
}

/// Run `runs` through `bench-stress-ref`.
fn execute(
    options: &Options,
    runs: &[design::Run],
) -> Result<(std::path::PathBuf, std::process::ExitStatus)> {
    let workloads = runs.iter().map(|r| {
        let mut a = vec!["--opt".to_owned(), design::mask(&options.names, r)];
        a.extend(options.stress_args.iter().cloned());
        a
    });
    launch(options, workloads.collect())
}

/// One quick run with every switch on: stop with a single reason before the batch spends its budget.
fn preflight(options: &Options) -> Result<()> {
    println!("stress-batch: preflight (build, counters, one quick run)");
    let quick = ["--opt", "all", "--quick"].map(str::to_owned).to_vec();
    let (dir, status) = launch(options, vec![quick])?;
    let found = preflight::inspect(&dir.join("run-001"), status.success());
    preflight::verdict(&found).inspect(|()| println!("stress-batch: preflight passed"))
}

pub fn run(args: &[String]) -> ExitCode {
    finish(run_inner(args))
}
