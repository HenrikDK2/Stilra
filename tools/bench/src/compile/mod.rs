//! `compile`: what a change costs the compiler, base against head.
//!
//! Two persistent lane worktrees (`.target/c/w-base`, `w-head`, each with its own warm target
//! directory) are reset to the refs and built with sccache off and an explicit
//! `CARGO_INCREMENTAL`. The primary metric is user instructions over the whole cargo tree
//! (`perf stat -e instructions:u`), which other agents compiling at the same time barely move;
//! wall time is secondary. Without perf (cloud containers) wall time is primary and cargo's
//! per-unit `--timings` report explains it. Scenarios: an unchanged rebuild, then for each
//! `--touch CRATE` a scripted one-line edit followed by the incremental rebuild. `--prefixes`
//! builds each commit of `base..head` in the warm head lane, one on top of the next, to
//! attribute the cost per change inside a batch.

pub(crate) mod measure;
mod report;
mod scenario;

use crate::common::{Result, repo};
use crate::micro::tree::Tree;
use measure::Sample;
use report::{Row, Step};
use std::process::ExitCode;

const USAGE: &str = concat!(
    "usage: compile [--base REF] [--head REF] [--profile dev|bench-fast|release] ",
    "[--touch CRATE]... [--package PKG]... [--runs N] [--incremental 0|1] [--jobs N] [--prefixes]"
);

struct Options {
    base: String,
    head: String,
    profile: String,
    touch: Vec<String>,
    packages: Vec<String>,
    runs: usize,
    incremental: Option<String>,
    jobs: Option<String>,
    prefixes: bool,
}

pub fn run(args: &[String]) -> ExitCode {
    match parse(args).and_then(|options| execute(&options)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("compile: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse(args: &[String]) -> Result<Options> {
    let mut options = Options {
        base: "origin/dev".into(),
        head: "HEAD".into(),
        profile: "dev".into(),
        touch: Vec::new(),
        packages: Vec::new(),
        runs: 3,
        incremental: None,
        jobs: None,
        prefixes: false,
    };
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let mut value = || {
            words
                .next()
                .cloned()
                .ok_or(format!("{word} needs a value\n{USAGE}"))
        };
        match word.as_str() {
            "--base" => options.base = value()?,
            "--head" => options.head = value()?,
            "--profile" => options.profile = value()?,
            "--touch" => options.touch.push(value()?),
            "--package" => options.packages.push(value()?),
            "--incremental" => {
                options.incremental = Some(value()?)
                    .filter(|v| matches!(v.as_str(), "0" | "1"))
                    .ok_or("--incremental takes 0 or 1")
                    .map(Some)?;
            }
            "--jobs" => options.jobs = Some(value()?),
            "--runs" => {
                options.runs = value()?
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("--runs takes a positive number")?;
            }
            "--prefixes" => options.prefixes = true,
            _ => return Err(format!("unknown option {word}\n{USAGE}")),
        }
    }
    if options.packages.is_empty() {
        options.packages.push("stilra-wm".into());
    }
    if options.incremental.is_none() {
        // An explicit choice, never the ambient one: dev-like profiles build incrementally.
        options.incremental = Some(
            if options.profile == "release" {
                "0"
            } else {
                "1"
            }
            .into(),
        );
    }
    Ok(options)
}

fn cargo_args(options: &Options) -> Vec<String> {
    let mut args: Vec<String> = [
        "build",
        "--quiet",
        "--locked",
        "--profile",
        &options.profile,
    ]
    .map(String::from)
    .into();
    for package in &options.packages {
        args.extend(["-p".into(), package.clone()]);
    }
    if options.profile == "dev" {
        args.extend(["--features".into(), "stilra-sys/test-switches".into()]);
    }
    if let Some(jobs) = &options.jobs {
        args.extend(["--jobs".into(), jobs.clone()]);
    }
    args
}

struct Lane {
    tree: Tree,
    env: Vec<(String, String)>,
}

impl Lane {
    fn new(options: &Options, name: &str, reference: &str) -> Result<Lane> {
        let tree = Tree::lane(".target/c", name, reference)?;
        let target = tree.target.as_ref().map(|t| t.display().to_string());
        let env = vec![
            ("RUSTC_WRAPPER".into(), String::new()),
            ("STILRA_SCCACHE".into(), "0".into()),
            (
                "CARGO_INCREMENTAL".into(),
                options.incremental.clone().unwrap_or_default(),
            ),
            ("CARGO_TARGET_DIR".into(), target.unwrap_or_default()),
            (
                "CARGO_RESOLVER_FEATURE_UNIFICATION".into(),
                if options.profile == "dev" {
                    "workspace"
                } else {
                    "package"
                }
                .into(),
            ),
        ];
        Ok(Lane { tree, env })
    }

    fn build(&self, args: &[String], perf: bool) -> Result<Sample> {
        measure::build(&self.tree.root, args, &self.env, perf)
    }
}

fn execute(options: &Options) -> Result<()> {
    let _lease = crate::lane::Lease::acquire(&repo::root().join(".target/c/owner.lock"))?;
    let perf = measure::perf_available();
    let args = cargo_args(options);
    let base = Lane::new(options, "base", &options.base)?;
    let head = Lane::new(options, "head", &options.head)?;
    eprintln!(
        "compile: {} lanes {} .. {}, profile {}, {}",
        if perf { "perf" } else { "wall-time (no perf)" },
        base.tree.revision,
        head.tree.revision,
        options.profile,
        options.packages.join(",")
    );
    for lane in [&base, &head] {
        eprintln!("compile: warming {}", lane.tree.revision);
        lane.build(&args, false)?;
    }
    let mut rows = Vec::new();
    for touch in std::iter::once(None).chain(options.touch.iter().map(Some)) {
        let scenario = touch.map_or("no change".into(), |name| format!("edit {name}"));
        let mut row = Row {
            scenario,
            base: Vec::new(),
            head: Vec::new(),
        };
        measure_runs(options, &args, perf, [&base, &head], touch, &mut row)?;
        rows.push(row);
    }
    let context = format!(
        "base {} ({}), head {} ({}), profile {}, CARGO_INCREMENTAL={}, sccache off, {} runs.",
        options.base,
        base.tree.revision,
        options.head,
        head.tree.revision,
        options.profile,
        options.incremental.as_deref().unwrap_or("?"),
        options.runs
    );
    let mut text = report::compare(&rows, perf, &context);
    if options.prefixes {
        let steps = prefix_steps(options, &args, perf, &head)?;
        text += &report::prefixes(&steps, perf);
    }
    save(&text)
}

/// Alternate base-first and head-first so drift cancels; each run makes a new edit.
fn measure_runs(
    options: &Options,
    args: &[String],
    perf: bool,
    lanes: [&Lane; 2],
    touch: Option<&String>,
    row: &mut Row,
) -> Result<()> {
    let mut files: Vec<Option<scenario::Original>> = lanes
        .iter()
        .map(|l| {
            touch
                .map(|name| {
                    scenario::crate_source(&l.tree.root, name, args, &l.env)
                        .and_then(scenario::Original::read)
                })
                .transpose()
        })
        .collect::<Result<_>>()?;
    for round in 0..options.runs {
        let order = if round % 2 == 0 { [0, 1] } else { [1, 0] };
        for side in order {
            if let Some(file) = &files[side] {
                scenario::edit(&file.file, round + 1)?;
            }
            let sample = lanes[side].build(args, perf)?;
            [&mut row.base, &mut row.head][side].push(sample);
        }
    }

    for (lane, file) in lanes.iter().zip(&mut files) {
        if let Some(file) = file {
            file.restore()?;
            lane.build(args, false)?;
        }
    }
    Ok(())
}

/// Reset the head lane to the base, warm it, then build each commit of `base..head` in turn.
fn prefix_steps(options: &Options, args: &[String], perf: bool, head: &Lane) -> Result<Vec<Step>> {
    let list = scenario::commits(&options.base, &options.head)?;
    let first = Tree::lane(".target/c", "head", &options.base)?;
    eprintln!("compile: prefixes: warming at {}", first.revision);
    head.build(args, false)?;
    let mut steps = Vec::new();
    for (sha, subject) in list {
        Tree::lane(".target/c", "head", &sha)?;
        eprintln!("compile: prefix {sha} {subject}");
        steps.push(Step {
            commit: sha,
            subject,
            sample: head.build(args, perf)?,
        });
    }
    Ok(steps)
}

fn save(text: &str) -> Result<()> {
    let path = repo::root().join(".target/compile-bench/report.md");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("{text}\nreport: {}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn defaults_and_flags() {
        let options = parse(&words(
            "--touch wm --touch stilra-sys --profile release --prefixes",
        ))
        .unwrap();
        assert_eq!(options.touch, ["wm", "stilra-sys"]);
        assert_eq!(options.packages, ["stilra-wm"]);
        assert_eq!(
            parse(&words("--package wm-core")).unwrap().packages,
            ["wm-core"]
        );
        assert_eq!(options.incremental.as_deref(), Some("0"));
        assert!(options.prefixes);
        assert_eq!(parse(&[]).unwrap().incremental.as_deref(), Some("1"));
        assert!(parse(&words("--bogus")).is_err());
        assert!(parse(&words("--runs 0")).is_err());
        assert!(parse(&words("--incremental 2")).is_err());
    }

    #[test]
    fn dev_builds_with_the_test_switches() {
        let args = cargo_args(&parse(&[]).unwrap());
        let switches = ["--features", "stilra-sys/test-switches"];
        assert!(args.windows(2).any(|w| w == switches));
        assert!(args.windows(2).any(|w| w == ["-p", "stilra-wm"]));
    }
}
