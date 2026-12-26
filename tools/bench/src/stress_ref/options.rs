//! Wrapper arguments; the selected revision remains the owner of stress options.

use crate::common::{Result, json::Json};
use std::fs;

pub(super) const USAGE: &str = "usage: bench-stress-ref REF [--runs N] [--lane NAME] [--profile bench-fast|release] [--store-baseline | --against-baseline | --switch NAME[,NAME]] [--workloads FILE | -- STRESS_ARGS...] (the runner owns --out)";

/// Shared per-SHA baseline use: `--store-baseline` fills it (once per commit), `--against-baseline`
/// compares the run to the stored `origin/dev` baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Baseline {
    Off,
    Store,
    Against,
}

#[derive(Debug, PartialEq)]
pub(super) struct Options {
    pub baseline: Baseline,
    pub reference: String,
    pub runs: usize,
    pub workloads: Vec<Vec<String>>,
    pub batch: bool,
    /// Persistent build lane: one worktree and target directory reused across commits.
    pub lane: Option<String>,
    pub profile: String,
    /// Same-build confirmation: runs alternate between these switches off and all on.
    pub switch: Option<String>,
}

/// Comma list of switch names; the registry check is `just opt lint`'s.
fn switch_list(text: &str) -> Result<String> {
    let valid = |n: &str| {
        !n.is_empty()
            && n.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    };
    if !text.split(',').all(valid) || text.split(',').any(|n| matches!(n, "all" | "none")) {
        return Err("--switch takes comma-separated switch names".into());
    }
    Ok(text.into())
}

fn workloads(path: &str) -> Result<Vec<Vec<String>>> {
    let text = fs::read_to_string(path).map_err(|error| format!("workloads {path:?}: {error}"))?;
    let Json::Arr(rows) = Json::parse(&text)? else {
        return Err("--workloads requires a nonempty JSON array of argument arrays".into());
    };
    if rows.is_empty() {
        return Err("--workloads requires at least one workload".into());
    }
    rows.into_iter()
        .map(|row| {
            let Json::Arr(args) = row else {
                return Err("each workload must be an array of strings".into());
            };
            args.into_iter()
                .map(|arg| match arg {
                    Json::Str(value) if !value.contains('\0') => Ok(value),
                    _ => Err("workload arguments must be strings without NUL bytes".into()),
                })
                .collect()
        })
        .collect()
}

/// `--switch A,B`: two workloads of one build, A and B off then everything on.
fn expand_switch(options: &mut Options) -> Result<()> {
    let Some(names) = &options.switch else {
        return Ok(());
    };
    let base = &options.workloads[0];
    if options.batch || options.baseline != Baseline::Off || options.lane.is_some() {
        return Err("--switch takes one workload, no baseline mode and no --lane".into());
    }
    if options.runs < 2 || base.iter().any(|a| a == "--opt") {
        return Err("--switch needs --runs 2 or more and no --opt in the workload".into());
    }
    let with = |mask: String| [base.clone(), vec!["--opt".into(), mask]].concat();
    options.workloads = vec![
        with(format!("all,-{}", names.replace(',', ",-"))),
        with("all".into()),
    ];
    options.batch = true;
    Ok(())
}

pub(crate) fn validate_lane(name: &str) -> Result<()> {
    let valid = (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    valid
        .then_some(())
        .ok_or_else(|| "--lane requires 1-32 characters of [A-Za-z0-9_-]".into())
}

pub(super) fn parse(args: &[String]) -> Result<Options> {
    let reference = args.first().ok_or(USAGE)?;
    if reference.is_empty() || reference.starts_with('-') || reference.chars().any(char::is_control)
    {
        return Err(USAGE.into());
    }
    let mut options = Options {
        baseline: Baseline::Off,
        reference: reference.clone(),
        runs: 3,
        workloads: vec![Vec::new()],
        batch: false,
        lane: None,
        profile: "release".into(),
        switch: None,
    };
    let mut rest = args[1..].iter();
    let mut runs_given = false;
    let mut profile_given = false;
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--runs" if !runs_given => {
                let value = rest.next().ok_or("--runs requires a positive integer")?;
                options.runs = value
                    .parse()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or("--runs requires a positive integer")?;
                runs_given = true;
            }
            "--lane" if options.lane.is_none() => {
                let name = rest.next().ok_or("--lane requires a name")?;
                validate_lane(name)?;
                options.lane = Some(name.clone());
            }
            "--profile" if !profile_given => {
                let name = rest.next().ok_or("--profile requires a name")?;
                if !matches!(name.as_str(), "release" | "bench-fast") {
                    return Err("--profile must be release or bench-fast".into());
                }
                options.profile.clone_from(name);
                profile_given = true;
            }
            "--store-baseline" | "--against-baseline" if options.baseline == Baseline::Off => {
                options.baseline = if flag == "--store-baseline" {
                    Baseline::Store
                } else {
                    Baseline::Against
                };
            }
            "--switch" if options.switch.is_none() => {
                let names = rest.next().ok_or("--switch requires switch names")?;
                options.switch = Some(switch_list(names)?);
            }
            "--workloads" if !options.batch => {
                options.workloads = workloads(rest.next().ok_or("--workloads requires a file")?)?;
                options.batch = true;
            }
            "--" if !options.batch => {
                options.workloads[0] = rest.cloned().collect();
                break;
            }
            _ => return Err(format!("unexpected argument {flag:?}; {USAGE}")),
        }
    }
    expand_switch(&mut options)?;
    if options
        .workloads
        .iter()
        .flatten()
        .any(|arg| arg == "--out" || arg.starts_with("--out="))
    {
        return Err("--out is reserved for the stress runner".into());
    }
    if options.baseline != Baseline::Off && (options.batch || options.runs < 2) {
        return Err("baseline runs take one workload and --runs 2 or more".into());
    }
    if options.baseline != Baseline::Off && options.lane.is_some() {
        return Err("baseline runs do not use --lane (a lane is not tied to one commit)".into());
    }
    if options.batch
        && options
            .workloads
            .iter()
            .any(|w| w.iter().any(|a| a == "--opt") && crate::stress_probe::probe_only(w))
    {
        return Err("a --opt workload cannot use desktop, focus, hidden-workspace or startup modes: they write only a coverage table (no CPU, lag, PSS or switch hits)".into());
    }
    options
        .runs
        .checked_mul(options.workloads.len())
        .ok_or("total workload run count is too large")?;
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).into()).collect()
    }

    #[test]
    fn defaults_and_forwarded_arguments_are_exact() {
        let parsed = parse(&args(&["origin/topic/one", "--", "--size", "a b;$x"]));
        assert_eq!(
            parsed,
            Ok(Options {
                baseline: Baseline::Off,
                reference: "origin/topic/one".into(),
                runs: 3,
                workloads: vec![args(&["--size", "a b;$x"])],
                batch: false,
                lane: None,
                profile: "release".into(),
                switch: None,
            })
        );
        assert_eq!(
            parse(&args(&["HEAD", "--runs", "2"])).map(|options| options.runs),
            Ok(2)
        );
    }

    #[test]
    fn lane_and_profile_are_parsed() {
        let parsed = parse(&args(&[
            "HEAD",
            "--lane",
            "perf-1",
            "--profile",
            "bench-fast",
        ]))
        .unwrap();
        assert_eq!(parsed.lane.as_deref(), Some("perf-1"));
        assert_eq!(parsed.profile, "bench-fast");
    }

    #[test]
    fn baseline_modes_are_exclusive_and_need_repeated_single_workloads() {
        let mode = |flag: &str| parse(&args(&["HEAD", flag])).map(|o| o.baseline);
        assert_eq!(mode("--store-baseline"), Ok(Baseline::Store));
        assert_eq!(mode("--against-baseline"), Ok(Baseline::Against));
        for words in [
            vec!["HEAD", "--store-baseline", "--against-baseline"],
            vec!["HEAD", "--against-baseline", "--runs", "1"],
            vec!["HEAD", "--store-baseline", "--lane", "a"],
        ] {
            assert!(parse(&args(&words)).is_err(), "{words:?}");
        }
    }

    #[test]
    fn switch_builds_an_off_and_an_on_workload() {
        let parsed = parse(&args(&[
            "HEAD", "--switch", "a,b", "--runs", "2", "--", "--quick",
        ]));
        let parsed = parsed.unwrap();
        assert_eq!(
            parsed.workloads[0],
            args(&["--quick", "--opt", "all,-a,-b"])
        );
        assert_eq!(parsed.workloads[1], args(&["--quick", "--opt", "all"]));
        for words in [
            vec!["HEAD", "--switch", "all"],
            vec!["HEAD", "--switch", "a,,b"],
            vec!["HEAD", "--switch", "a", "--runs", "1"],
            vec!["HEAD", "--switch", "a", "--against-baseline"],
            vec!["HEAD", "--switch", "a", "--", "--opt", "none"],
        ] {
            assert!(parse(&args(&words)).is_err(), "{words:?}");
        }
    }

    #[test]
    fn malformed_wrapper_arguments_are_rejected() {
        for words in [
            vec![],
            vec!["--runs", "3"],
            vec!["main", "--runs"],
            vec!["main", "--runs", "0"],
            vec!["main", "--runs", "-1"],
            vec!["main", "--runs", "1.5"],
            vec!["main", "--runs", "999999999999999999999999"],
            vec!["main", "--runs", "2", "--runs", "3"],
            vec!["main", "--runs=3"],
            vec!["main", "--no-perf"],
            vec!["main", "other"],
            vec!["main", "--workloads"],
            vec!["main", "--lane"],
            vec!["main", "--lane", "a/b"],
            vec!["main", "--profile", "dev"],
            vec!["main\nother"],
        ] {
            assert!(parse(&args(&words)).is_err(), "{words:?}");
        }
    }

    #[test]
    fn output_cannot_escape_the_owned_directory() {
        for flag in ["--out", "--out=elsewhere"] {
            assert!(parse(&args(&["HEAD", "--", flag])).is_err());
        }
    }
}
