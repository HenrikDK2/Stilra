//! `bench CRATE [FILTER] [--base REF] [--head REF|worktree] [--rounds N] [--json]`: build one
//! crate's `benches/` targets at two versions and compare them side by side.
//!
//! Only the crate and its dependencies build, with the `bench-fast` profile (the
//! `STILRA_BENCH_PROFILE` of `just stress`). The base defaults to `origin/dev` and builds in a
//! detached worktree under `.target/b/` with its own persistent target directory, so reruns
//! are incremental; the head defaults to the working tree and the normal target directory. Both
//! sides run the head's benchmark sources (see [`tree`]). Runs interleave base and head
//! (ABBA per round) at one iteration count per benchmark to cancel drift.

mod build;
mod cache;
mod measure;
pub(crate) mod report;
pub(crate) mod tree;

use crate::common::{Result, cargo};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};
use tree::Tree;

const USAGE: &str = "usage: bench CRATE [FILTER] [--base REF] [--head REF|worktree] [--rounds N] [--budget-ms N] [--json]";

struct Options {
    package: String,
    filter: Option<String>,
    base: String,
    head: Option<String>,
    rounds: usize,
    budget_ms: u64,
    json: bool,
}

pub fn run(args: &[String]) -> ExitCode {
    match parse(args).and_then(|options| compare(&options)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("bench: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse(args: &[String]) -> Result<Options> {
    let mut words = args.iter();
    let mut positional = Vec::new();
    let mut options = Options {
        package: String::new(),
        filter: None,
        base: "origin/dev".into(),
        head: None,
        rounds: 20,
        budget_ms: 1000,
        json: false,
    };

    while let Some(word) = words.next() {
        let mut value = || {
            words
                .next()
                .cloned()
                .ok_or(format!("{word} needs a value\n{USAGE}"))
        };

        match word.as_str() {
            "--base" => options.base = value()?,
            "--head" => options.head = Some(value()?).filter(|head| head != "worktree"),
            "--rounds" => {
                options.rounds = value()?
                    .parse()
                    .ok()
                    .filter(|rounds| *rounds > 0)
                    .ok_or("--rounds takes a positive number")?;
            }
            "--budget-ms" => {
                options.budget_ms = value()?
                    .parse()
                    .map_err(|_| "--budget-ms takes milliseconds")?;
            }
            "--json" => options.json = true,
            "-h" | "--help" => return Err(USAGE.into()),
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}\n{USAGE}")),
            _ => positional.push(word.clone()),
        }
    }

    let [package, rest @ ..] = positional.as_slice() else {
        return Err(USAGE.into());
    };

    options.package = package.clone();
    options.filter = match rest {
        [] => None,
        [filter] => Some(filter.clone()),
        _ => return Err(USAGE.into()),
    };

    Ok(options)
}

/// The workspace package named `name`, `stilra-NAME`, or whose directory is `name`.
fn resolve(name: &str) -> Result<(String, PathBuf)> {
    let packages = cargo::packages()?;
    let root = crate::common::repo::root();
    let wanted = Path::new(name.trim_end_matches('/'));
    let found = packages.iter().find(|package| {
        package.name == name
            || package.name == format!("stilra-{name}")
            || package.directory().strip_prefix(root).ok() == Some(wanted)
    });
    let package = found.ok_or_else(|| format!("no workspace crate {name}"))?;
    let directory = package
        .directory()
        .strip_prefix(root)
        .map_err(|_| format!("{} is outside the repository", package.name))?;

    if !package
        .targets
        .iter()
        .any(|target| target.kinds.iter().any(|kind| kind == "bench"))
    {
        return Err(format!(
            "{} has no [[bench]] targets; add benches/NAME.rs with harness = false \
             (docs/development/performance.md#crate-benchmarks)",
            package.name
        ));
    }

    Ok((package.name.clone(), directory.to_path_buf()))
}

fn compare(options: &Options) -> Result<()> {
    let started = Instant::now();
    let (package, directory) = resolve(&options.package)?;
    let head = match &options.head {
        Some(reference) => Tree::checkout(reference)?,
        None => Tree::working(),
    };
    let head_targets = build::targets(&head, &package)?;
    let built = started.elapsed();
    let mut jobs = Vec::new();

    for (target, head_exe) in &head_targets {
        for item in measure::list(head_exe, options.filter.as_deref())? {
            jobs.push((target.clone(), head_exe.clone(), item));
        }
    }

    if jobs.is_empty() {
        return Err("no benchmark matches".into());
    }

    // Pairs compare two functions of the head binary; the base builds only for the rest.
    let base_targets = if jobs.iter().all(|(_, _, item)| item.pair) {
        BTreeMap::new()
    } else {
        base_targets(options, &package, &directory, &head)?
    };
    let plan = measure::Plan {
        max_rounds: options.rounds,
        budget: Duration::from_millis(options.budget_ms),
    };
    let mut rows = Vec::new();

    for (target, head_exe, item) in &jobs {
        let base_exe = if item.pair {
            head_exe
        } else {
            base_targets
                .get(target)
                .ok_or(format!("bench target {target} missing at base"))?
        };
        let sides = measure::measure(item, [base_exe, head_exe], &plan)?;
        rows.push(report::row(&item.name, &sides));
    }

    println!(
        "{}",
        if options.json {
            report::json(&rows)
        } else {
            report::table(&rows)
        }
    );
    eprintln!(
        "bench: head build {:.1}s, total {:.1}s",
        built.as_secs_f64(),
        started.elapsed().as_secs_f64()
    );

    Ok(())
}

/// The base executables: cached by revision and head bench sources, else built in the base lane.
fn base_targets(
    options: &Options,
    package: &str,
    directory: &Path,
    head: &Tree,
) -> Result<BTreeMap<String, PathBuf>> {
    let profile = build::profile();
    let commit = crate::common::git::output(&[
        "rev-parse",
        "--verify",
        &format!("{}^{{commit}}", options.base),
    ])
    .map_err(|_| format!("unknown git ref {}", options.base))?;
    let entry = cache::entry(&commit, package, &profile, &head.root, directory);

    if let Some(found) = cache::load(&entry) {
        eprintln!("bench: base {} cached", options.base);
        return Ok(found);
    }

    let base = Tree::checkout(&options.base)?;
    base.overlay(head, directory)?;
    eprintln!("bench: base {} ({})", options.base, base.revision);
    let found = build::targets(&base, package)?;
    cache::store(&entry, &found);

    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn options_default_to_origin_dev_against_the_worktree() {
        let options = parse(&words("json parse/ --rounds 2")).unwrap();
        assert_eq!(
            (options.package.as_str(), options.base.as_str()),
            ("json", "origin/dev")
        );
        assert_eq!(options.filter.as_deref(), Some("parse/"));
        assert_eq!((options.head, options.rounds), (None, 2));
        let options = parse(&words("json --head worktree --base HEAD~1")).unwrap();
        assert_eq!((options.head, options.base.as_str()), (None, "HEAD~1"));
        for line in ["", "a b c", "json --rounds 0", "json --fast"] {
            assert!(parse(&words(line)).is_err(), "{line}");
        }
    }
}
