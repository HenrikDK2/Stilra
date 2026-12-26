//! Run one benchmark on both sides until its verdict is settled or the budget is spent.

use super::guard::{self, Guard};
use super::report::{self, Side};
use crate::common::Result;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// Rounds before the verdict may settle, and the sample count of one run.
const MIN_ROUNDS: usize = 4;
const SAMPLES: usize = 5;
/// Warm-up of the calibration run; each timed run warms once more at the fixed count.
const WARMUP_MS: &str = "30";
/// A round with this many interrupted samples on one side ran beside other work.
const PREEMPTED_SAMPLES: u64 = 2;
/// Reruns of contended rounds per benchmark; later contended rounds are kept and marked.
const MAX_RERUNS: usize = 6;

pub struct Plan {
    pub max_rounds: usize,
    pub budget: Duration,
    /// Arguments for every benchmark process: `--counters`, `--pin CPUS`.
    pub extra: Vec<String>,
}

/// How a benchmark's two sides come about.
#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    /// Two builds of the same function (base and head executable).
    Plain,
    /// `Bench::run_pair`: both arms inside the head binary.
    Pair,
    /// `Bench::run_switch`: one routine, the named `opt!` switch off then on.
    Switch(String),
}

pub struct Listed {
    pub name: String,
    pub kind: Kind,
}

impl Listed {
    /// Both sides run in the head binary.
    pub fn arms(&self) -> bool {
        self.kind != Kind::Plain
    }

    /// Arm names for the report; plain benchmarks have base and head.
    pub fn arm_names(&self) -> Option<[String; 2]> {
        let names = match self.kind {
            Kind::Plain => return None,
            Kind::Pair => ["old", "new"],
            Kind::Switch(_) => ["off", "on"],
        };

        Some(names.map(str::to_owned))
    }
}

pub fn list(exe: &Path, filter: Option<&str>) -> Result<Vec<Listed>> {
    let mut args = vec!["--list"];
    args.extend(filter);

    Ok(output(exe, &args)?
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (name, kind) = line.split_once('\t').unwrap_or((line, ""));
            let kind = match kind {
                "" => Kind::Plain,
                switch if switch.starts_with("switch:") => Kind::Switch(switch[7..].to_owned()),
                _ => Kind::Pair,
            };

            Listed {
                name: name.to_owned(),
                kind,
            }
        })
        .collect())
}

pub struct Measured {
    pub sides: [Side; 2],
    pub host: guard::Report,
    /// Contended rounds measured again.
    pub reruns: usize,
}

/// Calibrate once on the base, then alternate base and head at that iteration count. Arms run
/// interleaved inside `exes[1]`, one process per round. Rounds beside other work rerun.
pub fn measure(item: &Listed, exes: [&Path; 2], plan: &Plan, guard: &Guard) -> Result<Measured> {
    let before = guard.mark();
    let name = item.name.as_str();
    let calibration = run(exes[0], name, None, 1, &plan.extra)?;
    if calibration.1.is_some() != item.arms() {
        return Err(format!(
            "{name}: calibration does not match the listed benchmark arms"
        ));
    }

    let iters = calibration.0.iters.to_string();
    let (sides, reruns, contended_rounds) = collect(plan, name, |round| {
        one_round(item, exes, name, &iters, round, plan)
    })?;
    let mut host = guard.report(&before, &guard.mark());
    host.contended |= contended_rounds > 0;

    Ok(Measured {
        sides,
        host,
        reruns,
    })
}

/// Rounds until the verdict settles; a contended round reruns (bounded) instead of counting.
fn collect(
    plan: &Plan,
    name: &str,
    mut next: impl FnMut(usize) -> Result<[Side; 2]>,
) -> Result<([Side; 2], usize, usize)> {
    let start = Instant::now();
    let mut sides = [Side::default(), Side::default()];
    let (mut round, mut reruns, mut contended) = (0, 0, 0);

    while round < plan.max_rounds {
        let got = next(round)?;

        if got.iter().any(|side| side.preempted >= PREEMPTED_SAMPLES) {
            if reruns < MAX_RERUNS {
                reruns += 1;
                continue;
            }

            contended += 1;
        }

        for (side, part) in sides.iter_mut().zip(got) {
            side.extend(part);
        }

        round += 1;

        if round >= MIN_ROUNDS && (settled(name, &sides) || start.elapsed() >= plan.budget) {
            break;
        }
    }

    Ok((sides, reruns, contended))
}

fn one_round(
    item: &Listed,
    exes: [&Path; 2],
    name: &str,
    iters: &str,
    round: usize,
    plan: &Plan,
) -> Result<[Side; 2]> {
    let mut sides = [Side::default(), Side::default()];

    if item.arms() {
        let (new, old) = run(exes[1], name, Some(iters), SAMPLES, &plan.extra)?;
        sides[0] = old.ok_or_else(|| format!("{name}: missing old benchmark arm"))?;
        sides[1] = new;
    } else {
        let order = if round.is_multiple_of(2) {
            [0, 1]
        } else {
            [1, 0]
        };

        for side in order {
            let (new, old) = run(exes[side], name, Some(iters), SAMPLES, &plan.extra)?;
            if old.is_some() {
                return Err(format!(
                    "{name}: expected a plain benchmark in {}",
                    exes[side].display()
                ));
            }

            sides[side] = new;
        }
    }

    Ok(sides)
}

/// The verdict cannot flip with more samples of the same noise: the delta is well inside the
/// threshold, or well outside it in both halves of the samples (a lucky early spread settles
/// nothing).
fn settled(name: &str, sides: &[Side; 2]) -> bool {
    let row = report::row(name, sides);
    let size = row.delta.abs();

    if size <= row.threshold * 0.5 {
        return true;
    }

    size >= row.threshold * 1.5
        && halves(sides).iter().all(|half| {
            let part = report::row(name, half);
            part.delta.signum() == row.delta.signum() && part.delta.abs() >= row.threshold
        })
}

/// The first and second half of the timing samples of both sides.
fn halves(sides: &[Side; 2]) -> [[Side; 2]; 2] {
    let part = |second: bool| {
        sides.each_ref().map(|side| {
            let middle = side.ns.len() / 2;
            let ns = if second {
                &side.ns[middle..]
            } else {
                &side.ns[..middle]
            };

            Side {
                iters: side.iters,
                ns: ns.to_vec(),
                ..Side::default()
            }
        })
    };

    [part(false), part(true)]
}

/// The new (head) side, and the old samples of a pair.
fn run(
    exe: &Path,
    name: &str,
    iters: Option<&str>,
    samples: usize,
    extra: &[String],
) -> Result<(Side, Option<Side>)> {
    let sample_arg = samples.to_string();
    let mut args = vec![name, "--exact", "--json", "--samples", &sample_arg];

    match iters {
        Some(iters) => args.extend(["--iters", iters]),
        None => args.extend(["--warmup-ms", WARMUP_MS]),
    }

    args.extend(extra.iter().map(String::as_str));
    let text = output(exe, &args)?;
    let mut lines = text.lines();
    let line = lines
        .next()
        .ok_or_else(|| format!("{name}: empty benchmark output"))?;
    if lines.any(|line| !line.trim().is_empty()) {
        return Err(format!("{name}: expected one benchmark result"));
    }

    let result = report::parse_line(line).map_err(|error| format!("{name}: {error}"))?;
    if result.0.ns.len() != samples
        || iters.is_some_and(|iters| iters != result.0.iters.to_string())
    {
        return Err(format!(
            "{name}: benchmark returned an unexpected sample or iteration count"
        ));
    }
    Ok(result)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn side(ns: &[f64]) -> Side {
        Side {
            iters: 1,
            ns: ns.to_vec(),
            ..Side::default()
        }
    }

    fn plan() -> Plan {
        Plan {
            max_rounds: 4,
            budget: Duration::from_secs(60),
            extra: Vec::new(),
        }
    }

    #[test]
    fn a_difference_seen_in_one_half_only_is_not_settled() {
        let base = side(&[100.0; 8]);
        let lucky = side(&[150.0, 150.0, 150.0, 150.0, 100.0, 100.0, 100.0, 100.0]);
        assert!(!settled("x", &[base, lucky]));
    }

    #[test]
    fn a_steady_difference_and_a_steady_tie_settle() {
        assert!(settled("x", &[side(&[100.0; 8]), side(&[150.0; 8])]));
        assert!(settled("x", &[side(&[100.0; 8]), side(&[100.0; 8])]));
    }

    #[test]
    fn contended_rounds_rerun_without_counting() {
        let mut calls = 0;
        let (sides, reruns, contended) = collect(&plan(), "x", |_| {
            calls += 1;
            let mut noisy = side(&[100.0]);
            noisy.preempted = if calls <= 2 { PREEMPTED_SAMPLES } else { 0 };
            Ok([side(&[100.0]), noisy])
        })
        .unwrap();
        assert_eq!((reruns, contended, calls), (2, 0, 6));
        assert_eq!(sides[1].ns.len(), 4, "reruns add no samples");
    }

    #[test]
    fn reruns_are_bounded_and_later_contended_rounds_are_kept() {
        let (sides, reruns, contended) = collect(&plan(), "x", |_| {
            let mut noisy = side(&[100.0]);
            noisy.preempted = 5;
            Ok([side(&[100.0]), noisy])
        })
        .unwrap();
        assert_eq!((reruns, contended, sides[0].ns.len()), (MAX_RERUNS, 4, 4));
    }

    #[test]
    fn listings_name_the_kind() {
        let item = |kind| Listed {
            name: "n".into(),
            kind,
        };
        assert!(!item(Kind::Plain).arms() && item(Kind::Plain).arm_names().is_none());
        assert_eq!(
            item(Kind::Pair).arm_names(),
            Some(["old".into(), "new".into()])
        );
        let switch = item(Kind::Switch("x".into()));
        assert_eq!(switch.arm_names(), Some(["off".into(), "on".into()]));
    }
}
