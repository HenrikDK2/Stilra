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
pub(crate) mod report;
pub(crate) mod tree;

use crate::common::{Result, cargo};
use report::Side;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use tree::Tree;

const USAGE: &str =
    "usage: bench CRATE [FILTER] [--base REF] [--head REF|worktree] [--rounds N] [--json]";

struct Options {
    package: String,
    filter: Option<String>,
    base: String,
    head: Option<String>,
    rounds: usize,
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
        rounds: 6,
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
    let (package, directory) = resolve(&options.package)?;
    let head = match &options.head {
        Some(reference) => Tree::checkout(reference)?,
        None => Tree::working(),
    };
    let base = Tree::checkout(&options.base)?;
    base.overlay(&head, &directory)?;

    eprintln!(
        "bench: {package}: base {} ({}), head {}",
        options.base,
        base.revision,
        head.label()
    );
    let base_targets = build::targets(&base, &package)?;
    let head_targets = build::targets(&head, &package)?;
    let mut sides = Vec::new();

    for (target, head_exe) in &head_targets {
        let Some(base_exe) = base_targets.get(target) else {
            return Err(format!("bench target {target} missing at base"));
        };

        for name in list(head_exe, options.filter.as_deref())? {
            eprintln!("bench: {target}/{name}");
            sides.push(measure(&name, [base_exe, head_exe], options.rounds)?);
        }
    }

    if sides.is_empty() {
        return Err("no benchmark matches".into());
    }

    let rows: Vec<report::Row> = sides
        .iter()
        .map(|(name, sides)| report::row(name, sides))
        .collect();
    println!(
        "{}",
        if options.json {
            report::json(&rows)
        } else {
            report::table(&rows)
        }
    );

    Ok(())
}

fn list(exe: &Path, filter: Option<&str>) -> Result<Vec<String>> {
    let mut args = vec!["--list"];
    args.extend(filter);
    let text = output(exe, &args)?;

    Ok(text
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

/// Calibrate once on the base, then alternate base and head at that iteration count.
fn measure(name: &str, exes: [&PathBuf; 2], rounds: usize) -> Result<(String, [Side; 2])> {
    let calibration = run_one(exes[0], name, None, 1)?;
    let iters = calibration.iters.to_string();
    let mut sides = [Side::default(), Side::default()];

    for round in 0..rounds {
        let order = if round % 2 == 0 { [0, 1] } else { [1, 0] };

        for side in order {
            let sample = run_one(exes[side], name, Some(&iters), 5)?;
            sides[side].ns.extend(sample.ns);
            sides[side].iters = sample.iters;
        }
    }

    Ok((name.to_owned(), sides))
}

fn run_one(exe: &Path, name: &str, iters: Option<&str>, samples: usize) -> Result<Side> {
    let samples = samples.to_string();
    let mut args = vec![name, "--exact", "--json", "--samples", &samples];

    if let Some(iters) = iters {
        args.extend(["--iters", iters]);
    }

    report::parse_line(output(exe, &args)?.lines().next().unwrap_or_default())
}

fn output(exe: &Path, args: &[&str]) -> Result<String> {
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
