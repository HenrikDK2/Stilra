//! Validate every recording pair and publish its median timings together.

use super::{build, cargo, journeys, pair, same_cases, sandboxed, say, sayln, show_failure, spawn};
use crate::Outcome;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::path::Path;

/// Pairs of runs that one recording takes the median of.
const RECORD_RUNS: usize = 3;

const INVENTORY: &str = r#"
import json, sys
doc = json.load(sys.stdin)
for binary, suite in doc["rust-suites"].items():
    if suite["status"] == "listed":
        for name, test in suite["testcases"].items():
            if test["filter-match"]["status"] == "matches" and not test["ignored"]:
                print(binary + " " + name)
"#;

fn inventory(
    root: &Path,
    packages: &[String],
    filter: Option<&str>,
) -> Result<BTreeSet<String>, String> {
    let mut list = cargo::nextest(packages, &["--message-format", "json"], filter);
    list[2] = "list".into();
    let output = sandboxed(root, r#"exec "$@""#, &[], &list)
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|error| format!("nextest list: {error}"))?;
    if !output.status.success() {
        return Err(format!("nextest list: {}", output.status));
    }
    let records = cargo::json_records(&output.stdout, INVENTORY)?;
    let names = String::from_utf8(records).map_err(|error| error.to_string())?;
    if names.is_empty() {
        return Err("nextest listed no selected journeys; baseline retained".into());
    }
    Ok(names.lines().map(str::to_owned).collect())
}

/// Times every journey and writes those whose name contains the selector.
pub(super) fn record(
    root: &Path,
    logs: &Path,
    targets: BTreeSet<String>,
    which: &str,
    out: &mut String,
) -> Outcome {
    if targets.is_empty() {
        return Err("no journey targets; baseline retained".into());
    }
    let packages: BTreeSet<String> = targets
        .iter()
        .filter_map(|t| Some(t.split_once("::")?.0.to_string()))
        .collect();
    let packages: Vec<String> = packages.into_iter().collect();
    let (only, _) = journeys::filters(&targets);
    if let Some(code) = build(
        root,
        logs,
        &cargo::nextest(&packages, &["--no-run"], None),
        out,
    )? {
        return Ok(code);
    }
    let run = cargo::nextest(&packages, &cargo::RUN, only.as_deref());
    let expected = inventory(root, &packages, only.as_deref())?;
    let mut samples: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for attempt in 1..=RECORD_RUNS {
        let pair = pair(root, logs, &format!("record-{attempt}"), &run)?;
        if let Some(failure) = &pair.failed {
            sayln!(out, "slowest: nothing recorded");
            return Ok(show_failure(failure, out).max(1));
        }
        same_cases(expected.iter(), pair.times.keys(), "journey recording")?;
        for (name, seconds) in pair.times {
            samples.entry(name).or_default().push(seconds);
        }
    }
    let ran: BTreeMap<String, f64> = samples
        .into_iter()
        .filter_map(|(name, times)| Some((name, journeys::median(times)?)))
        .collect();
    let lock = record_lock(root)?;
    let path = root.join(journeys::FILE);
    let before = match fs::read_to_string(&path) {
        Ok(text) => journeys::parse(&text)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let after = journeys::update(&before, &ran, which)?;
    let text = journeys::format(&after);
    journeys::parse(&text)?;
    let staging = path.with_extension(format!("times.{}.partial", std::process::id()));
    fs::write(&staging, text)
        .and_then(|()| fs::rename(&staging, &path))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    drop(lock);
    say!(out, "{}", journeys::changes(&before, &after));
    Ok(0)
}

fn record_lock(root: &Path) -> Result<File, String> {
    let path = spawn::log_path(root, "slowest-record")?.with_extension("lock");
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    lock.lock()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(lock)
}
