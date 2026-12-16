//! `stress-batch REF --switches a,b,c [--design pb|foldover|ofat] [--replicates N] -- STRESS ARGS`:
//! screen several `opt!` switches in one batch on a build lane. Runs are randomized, each wave
//! adds an all-off center run, and every run passes `--opt MASK` to `bench-stress`.
//! `stress-batch --analyze RESULTS_DIR` redoes the report of a finished batch.

mod analyze;
mod design;
mod report;

use crate::common::json::Json;
use crate::common::{Result, finish};
use design::Kind;
use std::fs;
use std::io::{BufRead, BufReader};
use std::process::{Command, ExitCode, Stdio};

const USAGE: &str = "usage: stilra-bench stress-batch REF --switches a,b,c [--design pb|foldover|ofat] [--replicates N] [--metric cpu-s|cpu-per-frame|cpu-per-commit] [--lane NAME] [--seed N] [-- STRESS_ARGS...] | --analyze RESULTS_DIR [--metric M]";

struct Options {
    reference: String,
    names: Vec<String>,
    kind: Kind,
    waves: Option<usize>,
    metric: String,
    lane: String,
    seed: u64,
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
                if !report::PRIMARY.iter().any(|(m, ..)| *m == o.metric) {
                    return Err(format!("unknown metric {:?}\n{USAGE}", o.metric));
                }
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
    Ok(o)
}

fn strings(values: impl IntoIterator<Item = String>) -> Json {
    Json::Arr(values.into_iter().map(Json::Str).collect())
}

fn design_json(o: &Options, runs: &[design::Run]) -> Json {
    let kind = match o.kind {
        Kind::Pb => "pb",
        Kind::Foldover => "foldover",
        Kind::Ofat => "ofat",
    };
    let rows = runs.iter().map(|r| {
        Json::Obj(vec![
            ("center".into(), Json::Bool(r.center)),
            (
                "on".into(),
                Json::Arr(r.on.iter().map(|v| Json::Bool(*v)).collect()),
            ),
        ])
    });
    Json::Obj(vec![
        ("design".into(), Json::Str(kind.into())),
        ("seed".into(), Json::Num(o.seed as f64)),
        ("metric".into(), Json::Str(o.metric.clone())),
        ("switches".into(), strings(o.names.clone())),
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
    let workloads: Vec<Vec<String>> = runs
        .iter()
        .map(|r| {
            let mut a = vec!["--opt".to_owned(), design::mask(&o.names, r)];
            a.extend(o.stress_args.iter().cloned());
            a
        })
        .collect();
    let scratch = std::path::Path::new(".target/stress-batch");
    fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    let file = scratch.join(format!("workloads-{}.json", std::process::id()));
    let text = Json::Arr(workloads.into_iter().map(strings).collect()).write();
    fs::write(&file, text).map_err(|e| e.to_string())?;
    println!("stress-batch: {} runs on lane {}", runs.len(), o.lane);
    let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .args([
            "bench-stress-ref",
            &o.reference,
            "--lane",
            &o.lane,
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
    let dir =
        std::path::PathBuf::from(results.ok_or("bench-stress-ref reported no results directory")?);
    fs::write(dir.join("design.json"), design_json(&o, &runs).write())
        .map_err(|e| e.to_string())?;
    report::write(&dir, None)?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "some runs failed ({status}); report covers the finished runs"
        ))
    }
}

pub fn run(args: &[String]) -> ExitCode {
    finish(run_inner(args))
}
