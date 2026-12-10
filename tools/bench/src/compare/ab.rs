//! `bench-ab`: measure two builds in alternating pairs (port of scripts/bench/bench-ab): the
//! `--area` path on top of `bench-compare` and the scenario path in `scenario`.

use super::options::{Options, known_scenario, options, valid_size};
use super::scenario::{self, Job};
use super::{Args, Mode, load, measure_pair, metrics};
use crate::common::Result;
use crate::slot;
use crate::stage::public as stage;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const MIN_PAIR_SAMPLES: usize = 16;
const SANDBOXED: &str = "--sandboxed";
const SCENARIO_PAIRS: usize = 5;
const SCENARIO_ITERATIONS: usize = 100;

enum Work {
    Area(Args),
    Scenario(Job),
}

struct Ab {
    work: Work,
    report_dir: Option<PathBuf>,
    renderer: Option<String>,
    renderer_given: bool,
}

fn area_work(found: Options, before: String, after: String, area: String) -> Result<Work> {
    let mut inner = found.inner;

    if !Path::new(&before).is_dir() || !Path::new(&after).is_dir() {
        return Err("error: --area requires two prepared release directories".into());
    }

    if found.renderer_given {
        return Err(
            "error: --renderer applies to scenario runs; areas run software and vulkan".into(),
        );
    }

    if !inner.only.is_empty() && !stage::area_accepts_selection(&area, &inner.only) {
        return Err("error: --only requires workloads from the selected area".into());
    }

    inner.repeats.get_or_insert(8);
    inner.count.get_or_insert(match area.as_str() {
        _ if inner.full => 1000,
        "resize" | "video" => 100,
        _ => MIN_PAIR_SAMPLES.max(stage::MINIMAL_SAMPLES),
    });

    if inner.repeats < Some(3) || inner.count < Some(MIN_PAIR_SAMPLES) {
        return Err("error: --area requires at least three pairs of sixteen samples".into());
    }

    inner.mode = Mode::Round;
    inner.release_dirs = true;
    inner.before = PathBuf::from(before);
    inner.after = PathBuf::from(after);

    Ok(Work::Area(inner))
}

fn scenario_work(found: Options, sides: [String; 2], scenario: String) -> Result<Work> {
    if found.inner.full {
        return Err("error: --full requires --area".into());
    }

    if !found.inner.only.is_empty() {
        return Err("error: --only requires workloads from the selected area".into());
    }

    if !known_scenario(&scenario) {
        return Err(format!("error: invalid scenario {scenario:?}"));
    }

    let pairs = found.inner.repeats.unwrap_or(SCENARIO_PAIRS);
    let iterations = found.inner.count.unwrap_or(SCENARIO_ITERATIONS);

    if pairs.min(iterations) < 1 {
        return Err("error: pairs and iterations must be positive".into());
    }

    if found.load && scenario.starts_with("client-commit") {
        return Err("error: --load requires focus, launch or a grab scenario".into());
    }

    Ok(Work::Scenario(Job {
        sides,
        scenario,
        size: found.size,
        effects: found.effects,
        load: found.load,
        pairs,
        iterations,
        renderer: found.renderer,
        helper: found.helper,
        flow_client: found.flow_client,
    }))
}

fn parse(args: &[String]) -> Result<Ab> {
    let mut found = options(args)?;
    let positional = std::mem::take(&mut found.positional);
    let area = found.inner.area.clone();
    let report_dir = found.report_dir.take();
    let (renderer, renderer_given) = (found.renderer.clone(), found.renderer_given);

    if report_dir.as_deref().is_some_and(Path::exists) {
        return Err("error: --report-dir must be a new directory".into());
    }

    if !valid_size(&found.size) {
        return Err("error: invalid output size".into());
    }

    let work = match (area, positional.as_slice()) {
        (Some(area), [before, after]) => area_work(found, before.clone(), after.clone(), area)?,
        (None, [before, after, scenario]) => {
            scenario_work(found, [before.clone(), after.clone()], scenario.clone())?
        }
        (None, [_, _]) | (Some(_), [_, _, _]) => {
            return Err("error: provide a scenario or --area".into());
        }
        _ => return Err("error: expected A and B".into()),
    };

    Ok(Ab {
        work,
        report_dir,
        renderer,
        renderer_given,
    })
}

fn measure_area(inner: &Args, report_dir: Option<&Path>) -> Result<u8> {
    let scratch = stage::tempdir("wm-bench-ab")?;
    let outcome = (|| {
        let (before, after) = measure_pair(&scratch, inner)?;

        if let Some(directory) = report_dir {
            std::fs::create_dir(directory).map_err(|e| format!("{}: {e}", directory.display()))?;

            for path in [&before, &after] {
                let name = path.file_name().unwrap_or_default();
                std::fs::copy(path, directory.join(name)).map_err(|e| e.to_string())?;
            }
        }

        let (old, new) = (load::load(&before)?, load::load(&after)?);
        let pairs = metrics::comparison(&old, &new, &[], inner.area.as_deref())?;

        Ok(metrics::round_report(&pairs))
    })();

    let _ = std::fs::remove_dir_all(scratch);

    outcome
}

fn measure(ab: &Ab) -> Result<u8> {
    match &ab.work {
        Work::Area(inner) => measure_area(inner, ab.report_dir.as_deref()),
        Work::Scenario(job) => scenario::measure(job, ab.report_dir.as_deref()),
    }
}

/// Hold the host slot, then run the measurement in the sandbox; the exit code is the child's.
/// The renderer travels as an argument because the sandbox may scrub the environment.
fn sandboxed(args: &[String], ab: &Ab) -> Result<u8> {
    match ab.work {
        Work::Area(_) => slot::claim()?,
        Work::Scenario(_) => crate::stage::runner::claim_timed()?,
    }

    let mut command = Command::new("scripts/dev/sandbox");
    command
        .arg(std::env::current_exe().map_err(|e| e.to_string())?)
        .arg("bench-ab")
        .arg(SANDBOXED)
        .args(args)
        .env("WM_BENCH_REVISION", stage::git_revision());

    if let (Some(name), false, Work::Scenario(_)) = (&ab.renderer, ab.renderer_given, &ab.work) {
        command.args(["--renderer", name]);
    }

    slot::mark_child(&mut command);
    let status = command
        .status()
        .map_err(|e| format!("scripts/dev/sandbox: {e}"))?;

    Ok(status.code().map_or(1, |c| c as u8))
}

pub fn run(args: &[String]) -> ExitCode {
    let inner = args.first().is_some_and(|a| a == SANDBOXED);
    let rest = if inner { &args[1..] } else { args };

    let ab = match parse(rest) {
        Ok(ab) => ab,
        Err(message) => {
            eprintln!("{message}");

            return ExitCode::from(2);
        }
    };

    match if inner {
        measure(&ab)
    } else {
        sandboxed(rest, &ab)
    } {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    fn area_args(ab: Result<Ab>) -> Option<(Option<usize>, Option<usize>)> {
        match ab.ok()?.work {
            Work::Area(inner) => Some((inner.repeats, inner.count)),
            Work::Scenario(_) => None,
        }
    }

    #[test]
    fn scenario_defaults_and_conflicts() {
        let job = parse(&words("a b client-commit"))
            .ok()
            .and_then(|ab| match ab.work {
                Work::Scenario(job) => Some((job.pairs, job.iterations, job.sides)),
                Work::Area(_) => None,
            });

        assert_eq!(job, Some((5, 100, ["a".to_owned(), "b".to_owned()])));
        assert!(parse(&words("a b")).is_err());
        assert!(parse(&words("a b nope")).is_err());
        assert!(parse(&words("a b client-commit --load")).is_err());
        assert!(parse(&words("a b focus --full")).is_err());
        assert!(parse(&words("a b focus -n 0")).is_err());
    }

    #[test]
    fn area_and_scenario_together_are_rejected() {
        let temp = std::env::temp_dir();
        let dir = temp.display();

        assert!(parse(&words(&format!("{dir} {dir} focus --area color"))).is_err());
    }

    #[test]
    fn small_samples_are_rejected() {
        let temp = std::env::temp_dir();
        let dir = temp.display();
        let few = format!("{dir} {dir} --area color -n 2");

        assert!(parse(&words(&few)).is_err());
    }

    #[test]
    fn area_rejects_an_explicit_renderer() {
        let temp = std::env::temp_dir();
        let dir = temp.display();

        assert!(
            parse(&words(&format!(
                "{dir} {dir} --area color --renderer vulkan"
            )))
            .is_err()
        );
    }

    #[test]
    fn defaults_follow_the_area() {
        let temp = std::env::temp_dir();
        let dir = temp.display();
        let color = area_args(parse(&words(&format!("{dir} {dir} --area color"))));
        let video = area_args(parse(&words(&format!("{dir} {dir} --area video"))));

        assert_eq!(color, Some((Some(8), Some(16))));
        assert_eq!(video.map(|(_, count)| count), Some(Some(100)));
    }
}
