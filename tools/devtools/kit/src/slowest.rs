//! `slowest [--base REF] [--min SECS]`: the changed crates' tests, twice at once; slow ones.
//! Journeys are compared to their recorded times instead ([`journeys`]), those that seem slower in a
//! second pair too; `--record` writes the times.
//! Both runs share one sandbox, so they also meet each other's files, sockets and locks.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use crate::{Outcome, cargo, changed, code_byte, journeys, root, say, sayln, spawn, timing};

/// Log lines shown when a run fails, of each failed test or else of the whole run.
const TAIL: usize = 30;

#[derive(Debug, PartialEq)]
struct Options {
    base: Option<String>,
    min: f64,
    /// Which journeys to record instead of checking.
    record: Option<String>,
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        base: None,
        min: 0.8,
        record: None,
    };
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let value = words
            .next()
            .ok_or_else(|| format!("`{word}` needs a value"))?;
        match word.as_str() {
            "--base" => options.base = Some(value.clone()),
            "--record" => options.record = Some(value.clone()),
            "--min" => {
                options.min = value
                    .parse()
                    .map_err(|_| format!("`{value}` is not a number of seconds"))?;
            }
            _ => return Err(format!("unknown argument `{word}`")),
        }
    }
    Ok(options)
}

/// Builds the tests and the `journey-wm` that app journeys drive, as `test-crates` does.
pub(crate) const BUILD: &str = r#"cargo flow-build --quiet --locked -p wm-journey --bin journey-wm &&
exec "$@""#;
/// Runs the command twice at once, each into its log; prints both exit codes. A shell starts
/// background jobs with interrupts ignored, which the tests would inherit: `env` undoes that.
const TWICE: &str = r#"one=$1 two=$2; shift 2
env --default-signal=INT,QUIT "$@" >"$one" 2>&1 & first=$!
"$@" >"$two" 2>&1; second=$?
wait "$first"; echo "$? $second""#;

/// `sh -c SCRIPT sh LOGS... cargo nextest run ...` in the sandbox of `test-crates`.
pub(crate) fn sandboxed(
    workspace: &Path,
    script: &str,
    logs: &[&str],
    nextest: &[String],
) -> Command {
    let mut command = Command::new(workspace.join("tools/scripts/dev/sandbox"));
    command.current_dir(workspace).arg("env");
    command.args(timing::NEXTEST_ENV.map(|(name, value)| format!("{name}={value}")));
    command.args(["sh", "-c", script, "sh"]).args(logs);
    command.args(nextest);
    command
}

/// The two exit codes `TWICE` printed.
fn codes(text: &str) -> Option<[i32; 2]> {
    let (first, second) = text.lines().last()?.split_once(' ')?;
    Some([first.parse().ok()?, second.parse().ok()?])
}

/// The slower time of each test in two runs at once, or a report of what broke.
#[derive(Default)]
struct Pair {
    times: BTreeMap<String, f64>,
    /// Exit code, log and output of the first run that failed.
    failed: Option<(i32, &'static str, String)>,
}

/// The two logs of a pair. The sandbox can write below `.target` only.
type Logs = [&'static str; 2];
const TESTS: Logs = [".target/logs/slowest-1.log", ".target/logs/slowest-2.log"];
const JOURNEYS: Logs = [
    ".target/logs/slowest-journeys-1.log",
    ".target/logs/slowest-journeys-2.log",
];
/// The second pair, for journeys that the first one finds slower.
const AGAIN: Logs = [
    ".target/logs/slowest-journeys-again-1.log",
    ".target/logs/slowest-journeys-again-2.log",
];

fn build(root: &Path, nextest: &[String], out: &mut String) -> Result<Option<u8>, String> {
    let log = spawn::log_path(root, "slowest-build")?;
    let (code, text) = spawn::logged(&mut sandboxed(root, BUILD, &[], nextest), &log)?;
    if code == 0 {
        return Ok(None);
    }
    say!(out, "slowest: build failed\n{}", spawn::tail(&text, TAIL));
    Ok(Some(code_byte(code)))
}

fn pair(root: &Path, logs: Logs, nextest: &[String]) -> Result<Pair, String> {
    let folder = root.join(".target/logs");
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let both = spawn::log_path(root, "slowest")?;
    let (code, text) = spawn::logged(&mut sandboxed(root, TWICE, &logs, nextest), &both)?;
    let codes = codes(&text)
        .filter(|_| code == 0)
        .ok_or_else(|| format!("the sandbox failed\n{}", spawn::tail(&text, TAIL)))?;
    let mut pair = Pair {
        times: BTreeMap::new(),
        failed: None,
    };
    for (log, code) in logs.into_iter().zip(codes) {
        let path = root.join(log);
        let bytes =
            std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        timing::record(&mut pair.times, &text);
        if code != 0 && pair.failed.is_none() {
            pair.failed = Some((code, log, text));
        }
    }
    Ok(pair)
}

/// Compares the journeys that ran to their recorded times, in a second pair too when one is slower.
fn judge(root: &Path, ran: &Pair, nextest: &[String]) -> Result<(journeys::Verdict, Pair), String> {
    if ran.times.is_empty() {
        return Ok(Default::default());
    }
    let recorded = journeys::read(root)?;
    let mut verdict = journeys::compare(&ran.times, &recorded);
    let mut again = Pair::default();
    if !verdict.slower.is_empty() && ran.failed.is_none() {
        again = pair(root, AGAIN, nextest)?;
        verdict.confirm(&again.times, &recorded);
    }
    Ok((verdict, again))
}

fn show_failure((code, log, text): &(i32, &str, String), out: &mut String) -> u8 {
    let mut shown = timing::failures(text, TAIL);
    if shown.is_empty() {
        shown = spawn::tail(text, TAIL);
    }
    say!(out, "slowest: a run exited {code}; log {log}\n{shown}");
    code_byte(*code)
}

pub fn main(args: &[String], out: &mut String) -> Outcome {
    let options = options(args)?;
    let root = root()?;
    if let Some(which) = &options.record {
        return record(&root, which, out);
    }
    let base = options
        .base
        .as_deref()
        .unwrap_or_else(|| changed::default_base(&root));
    let changed = changed::crates(&root, base)?;
    if changed.is_empty() {
        sayln!(out, "slowest: no crate changed since {base}");
        return Ok(0);
    }
    let crates: Vec<String> = changed.iter().cloned().collect();
    if let Some(code) = build(&root, &cargo::nextest(&crates, &["--no-run"], None), out)? {
        return Ok(code);
    }
    // Journeys run in a pair of their own, as they are recorded: beside heavy unit tests single
    // ones take far longer while the rest do not.
    let targets: BTreeSet<String> = journeys::targets(&root)?
        .into_iter()
        .filter(|t| {
            t.split_once("::")
                .is_some_and(|(package, _)| changed.contains(package))
        })
        .collect();
    let (only, rest) = journeys::filters(&targets);
    let others = pair(
        &root,
        TESTS,
        &cargo::nextest(&crates, &cargo::RUN, rest.as_deref()),
    )?;
    let nextest = cargo::nextest(&crates, &cargo::RUN, only.as_deref());
    let ran = match &only {
        Some(_) => pair(&root, JOURNEYS, &nextest)?,
        None => Pair::default(),
    };
    let (verdict, again) = judge(&root, &ran, &nextest)?;
    let failed = [others.failed, ran.failed, again.failed];
    let (others, ran) = (others.times, ran.times);
    let slow: Vec<_> = timing::ranked(&others)
        .into_iter()
        .filter(|(_, seconds)| *seconds >= options.min)
        .collect();
    sayln!(
        out,
        "slowest: {} tests of {} ran twice at once; {} at or over {} s",
        ran.len() + others.len(),
        crates.join(", "),
        slow.len(),
        options.min
    );
    say!(out, "{}", timing::show(&slow));
    if !ran.is_empty() {
        say!(out, "{}", journeys::show(&verdict, ran.len()));
    }
    let failures: Vec<u8> = failed
        .iter()
        .flatten()
        .map(|failure| show_failure(failure, out))
        .collect();
    if let Some(code) = failures.first() {
        return Ok(*code);
    }
    Ok(u8::from(!slow.is_empty() || !verdict.passed()))
}

/// Pairs of runs that one recording takes the median of.
const RECORD_RUNS: usize = 3;

/// Times every journey and writes those whose name contains `which` (or all of them).
fn record(root: &Path, which: &str, out: &mut String) -> Outcome {
    let targets = journeys::targets(root)?;
    let packages: BTreeSet<String> = targets
        .iter()
        .filter_map(|t| Some(t.split_once("::")?.0.to_string()))
        .collect();
    let packages: Vec<String> = packages.into_iter().collect();
    let (only, _) = journeys::filters(&targets);
    if let Some(code) = build(root, &cargo::nextest(&packages, &["--no-run"], None), out)? {
        return Ok(code);
    }
    let run = cargo::nextest(&packages, &cargo::RUN, only.as_deref());
    let mut samples: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for _ in 0..RECORD_RUNS {
        let pair = pair(root, JOURNEYS, &run)?;
        if let Some(failure) = &pair.failed {
            sayln!(out, "slowest: nothing recorded");
            return Ok(show_failure(failure, out).max(1));
        }
        for (name, seconds) in pair.times {
            samples.entry(name).or_default().push(seconds);
        }
    }
    let ran: BTreeMap<String, f64> = samples
        .into_iter()
        .filter_map(|(name, times)| Some((name, journeys::median(times)?)))
        .collect();
    let before = if root.join(journeys::FILE).exists() {
        journeys::read(root)?
    } else {
        BTreeMap::new()
    };
    let after = journeys::update(&before, &ran, which)?;
    let path = root.join(journeys::FILE);
    std::fs::write(&path, journeys::format(&after))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    say!(out, "{}", journeys::changes(&before, &after));
    Ok(0)
}

#[cfg(test)]
mod tests;
