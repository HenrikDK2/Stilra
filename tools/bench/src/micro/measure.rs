//! Run one benchmark on both sides until its verdict is settled or the budget is spent.

use super::report::{self, Side};
use crate::common::Result;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// Rounds before the verdict may settle, and the sample count of one run.
const MIN_ROUNDS: usize = 3;
const SAMPLES: usize = 5;
/// Warm-up of the calibration run; each timed run warms once more at the fixed count.
const WARMUP_MS: &str = "30";

pub struct Plan {
    pub max_rounds: usize,
    pub budget: Duration,
}

pub struct Listed {
    pub name: String,
    /// Old and new are two functions of this one binary (`Bench::run_pair`).
    pub pair: bool,
}

pub fn list(exe: &Path, filter: Option<&str>) -> Result<Vec<Listed>> {
    let mut args = vec!["--list"];
    args.extend(filter);

    Ok(output(exe, &args)?
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (name, kind) = line.split_once('\t').unwrap_or((line, ""));
            Listed {
                name: name.to_owned(),
                pair: kind == "pair",
            }
        })
        .collect())
}

/// Calibrate once on the base, then alternate base and head at that iteration count. A pair
/// runs both sides interleaved inside `exes[1]`, so one process per round.
pub fn measure(item: &Listed, exes: [&Path; 2], plan: &Plan) -> Result<[Side; 2]> {
    let start = Instant::now();
    let name = item.name.as_str();
    let calibration = run(exes[0], name, None, 1)?;
    let iters = calibration.0.iters.to_string();
    let mut sides = [Side::default(), Side::default()];

    for round in 0..plan.max_rounds {
        if item.pair {
            let (new, old) = run(exes[1], name, Some(&iters), SAMPLES)?;
            sides[0].ns.extend(old.unwrap_or_default().ns);
            sides[0].iters = new.iters;
            sides[1].ns.extend(new.ns);
            sides[1].iters = new.iters;
        } else {
            let order = if round % 2 == 0 { [0, 1] } else { [1, 0] };

            for side in order {
                let (sample, _) = run(exes[side], name, Some(&iters), SAMPLES)?;
                sides[side].ns.extend(sample.ns);
                sides[side].iters = sample.iters;
            }
        }

        if round + 1 >= MIN_ROUNDS && (settled(name, &sides) || start.elapsed() >= plan.budget) {
            break;
        }
    }

    Ok(sides)
}

/// The verdict cannot flip with more samples of the same noise: the delta is well outside the
/// threshold, or well inside it.
fn settled(name: &str, sides: &[Side; 2]) -> bool {
    let row = report::row(name, sides);
    let size = row.delta.abs();

    size >= row.threshold * 1.5 || size <= row.threshold * 0.5
}

/// The new (head) side, and the old samples of a pair.
fn run(
    exe: &Path,
    name: &str,
    iters: Option<&str>,
    samples: usize,
) -> Result<(Side, Option<Side>)> {
    let samples = samples.to_string();
    let mut args = vec![name, "--exact", "--json", "--samples", &samples];

    match iters {
        Some(iters) => args.extend(["--iters", iters]),
        None => args.extend(["--warmup-ms", WARMUP_MS]),
    }

    let text = output(exe, &args)?;
    let line = text.lines().next().unwrap_or_default();

    Ok((report::parse_line(line)?, report::parse_old(line)))
}

pub fn output(exe: &Path, args: &[&str]) -> Result<String> {
    let result = Command::new(exe)
        .args(args)
        .output()
        .map_err(|error| format!("{}: {error}", exe.display()))?;

    if !result.status.success() {
        return Err(format!(
            "{} {args:?} failed: {}",
            exe.display(),
            String::from_utf8_lossy(&result.stderr).trim()
        ));
    }

    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
}
