//! `slowest [--base REF] [--min SECS]`: the changed crates' tests, twice at once; slow ones.
//! Journeys are compared to their recorded times instead ([`journeys`]), those that seem slower in a
//! second pair too; `--record` writes the times.
//! Both runs share one sandbox, so they also meet each other's files, sockets and locks.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

mod record;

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
                    .ok()
                    .filter(|value: &f64| value.is_finite() && *value >= 0.0)
                    .ok_or_else(|| {
                        format!("{value} is not a finite, nonnegative number of seconds")
                    })?;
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

struct FailedRun {
    code: i32,
    log: String,
    text: String,
}

/// The slower duration per test, or evidence of a failed command.
#[derive(Default)]
struct Pair {
    times: BTreeMap<String, f64>,
    failed: Option<FailedRun>,
}

/// One private log directory per invocation, inside the sandbox's writable mount.
fn log_dir(root: &Path) -> Result<PathBuf, String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);

    let time = SystemTime::UNIX_EPOCH
        .elapsed()
        .map_err(|error| error.to_string())?
        .as_nanos();
    let parent = Path::new(".target/logs");
    let absolute_parent = root.join(parent);
    fs::create_dir_all(&absolute_parent)
        .map_err(|error| format!("{}: {error}", absolute_parent.display()))?;
    let pid = std::process::id();
    loop {
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = parent.join(format!("slowest-{time}-{pid}-{sequence}"));
        let path = root.join(&dir);
        match fs::create_dir(&path) {
            Ok(()) => return Ok(dir),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }
}

fn build(
    root: &Path,
    log_dir: &Path,
    nextest: &[String],
    out: &mut String,
) -> Result<Option<u8>, String> {
    let log = root.join(log_dir).join("build.log");
    let (code, text) = spawn::logged(&mut sandboxed(root, BUILD, &[], nextest), &log)?;
    if code == 0 {
        return Ok(None);
    }

    say!(
        out,
        "slowest: build failed, log {}\n{}",
        log.display(),
        spawn::tail(&text, TAIL)
    );
    Ok(Some(code_byte(code)))
}

fn pair(root: &Path, log_dir: &Path, label: &str, nextest: &[String]) -> Result<Pair, String> {
    let logs = [1, 2].map(|side| {
        log_dir
            .join(format!("{label}-{side}.log"))
            .display()
            .to_string()
    });
    let both = root.join(log_dir).join(format!("{label}.log"));
    let names = logs.each_ref().map(String::as_str);
    let (code, text) = spawn::logged(&mut sandboxed(root, TWICE, &names, nextest), &both)?;
    let codes = codes(&text).filter(|_| code == 0).ok_or_else(|| {
        format!(
            "the sandbox failed, log {}\n{}",
            both.display(),
            spawn::tail(&text, TAIL)
        )
    })?;
    let read =
        |log: &str| fs::read_to_string(root.join(log)).map_err(|error| format!("{log}: {error}"));
    if let Some((log, code)) = logs.iter().zip(codes).find(|(_, code)| *code != 0) {
        return Ok(Pair {
            failed: Some(FailedRun {
                code,
                log: log.clone(),
                text: read(log)?,
            }),
            ..Pair::default()
        });
    }

    let complete =
        |log: &str| timing::completed(&read(log)?).map_err(|error| format!("{log}: {error}"));
    let mut times = complete(&logs[0])?;
    let second = complete(&logs[1])?;
    same_cases(times.keys(), second.keys(), label)?;
    for (name, value) in second {
        let first = times.get_mut(&name).ok_or("timing pair lost a test")?;
        *first = first.max(value);
    }

    Ok(Pair {
        times,
        failed: None,
    })
}

fn same_cases<'a>(
    expected: impl Iterator<Item = &'a String>,
    actual: impl Iterator<Item = &'a String>,
    label: &str,
) -> Result<(), String> {
    let expected: BTreeSet<_> = expected.collect();
    let actual: BTreeSet<_> = actual.collect();
    if expected == actual {
        return Ok(());
    }

    let missing: Vec<_> = expected.difference(&actual).copied().collect();
    let extra: Vec<_> = actual.difference(&expected).copied().collect();
    Err(format!(
        "{label}: incomplete timings; missing {missing:?}; extra {extra:?}"
    ))
}

/// Compares the journeys that ran to their recorded times, in a second pair too when one is slower.
fn judge(
    root: &Path,
    log_dir: &Path,
    ran: &Pair,
    nextest: &[String],
) -> Result<(journeys::Verdict, Pair), String> {
    if ran.times.is_empty() {
        return Ok(Default::default());
    }
    let recorded = journeys::read(root)?;
    let mut verdict = journeys::compare(&ran.times, &recorded);
    let mut again = Pair::default();
    if !verdict.slower.is_empty() && ran.failed.is_none() {
        again = pair(root, log_dir, "confirm", nextest)?;
        if again.failed.is_none() {
            same_cases(ran.times.keys(), again.times.keys(), "confirmation")?;
            verdict.confirm(&again.times, &recorded);
        }
    }
    Ok((verdict, again))
}

fn show_failure(failure: &FailedRun, out: &mut String) -> u8 {
    let FailedRun { code, log, text } = failure;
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
    let logs = log_dir(&root)?;
    let workspace = changed::Workspace::read(&root)?;
    if let Some(which) = &options.record {
        return record::record(&root, &logs, workspace.journeys, which, out);
    }
    let base = options
        .base
        .as_deref()
        .unwrap_or_else(|| changed::default_base(&root));
    let changed = workspace.affected(&root, base)?;
    if changed.is_empty() {
        sayln!(out, "slowest: no crate changed since {base}");
        return Ok(0);
    }
    let crates: Vec<String> = changed.iter().cloned().collect();
    if let Some(code) = build(
        &root,
        &logs,
        &cargo::nextest(&crates, &["--no-run"], None),
        out,
    )? {
        return Ok(code);
    }

    // Journeys run in a pair of their own, as they are recorded: beside heavy unit tests single
    // ones take far longer while the rest do not.
    let targets: BTreeSet<String> = workspace
        .journeys
        .into_iter()
        .filter(|t| {
            t.split_once("::")
                .is_some_and(|(package, _)| changed.contains(package))
        })
        .collect();
    let (only, rest) = journeys::filters(&targets);
    let others = pair(
        &root,
        &logs,
        "tests",
        &cargo::nextest(&crates, &cargo::RUN, rest.as_deref()),
    )?;
    let nextest = cargo::nextest(&crates, &cargo::RUN, only.as_deref());
    let ran = match &only {
        Some(_) => pair(&root, &logs, "journeys", &nextest)?,
        None => Pair::default(),
    };
    let (verdict, again) = judge(&root, &logs, &ran, &nextest)?;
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

#[cfg(test)]
mod tests;
