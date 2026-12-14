//! Wrapper arguments; the selected revision remains the owner of stress options.

use crate::common::{Result, json::Json};
use std::fs;

pub(super) const USAGE: &str = "usage: bench-stress-ref REF [--runs N] [--workloads FILE | -- STRESS_ARGS...] (the runner owns --out)";

#[derive(Debug, PartialEq)]
pub(super) struct Options {
    pub reference: String,
    pub runs: usize,
    pub workloads: Vec<Vec<String>>,
    pub batch: bool,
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

pub(super) fn parse(args: &[String]) -> Result<Options> {
    let reference = args.first().ok_or(USAGE)?;
    if reference.is_empty() || reference.starts_with('-') || reference.chars().any(char::is_control)
    {
        return Err(USAGE.into());
    }
    let mut options = Options {
        reference: reference.clone(),
        runs: 3,
        workloads: vec![Vec::new()],
        batch: false,
    };
    let mut rest = args[1..].iter();
    let mut runs_given = false;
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
    if options
        .workloads
        .iter()
        .flatten()
        .any(|arg| arg == "--out" || arg.starts_with("--out="))
    {
        return Err("--out is reserved for the stress runner".into());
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
                reference: "origin/topic/one".into(),
                runs: 3,
                workloads: vec![args(&["--size", "a b;$x"])],
                batch: false,
            })
        );
        assert_eq!(
            parse(&args(&["HEAD", "--runs", "2"])).map(|options| options.runs),
            Ok(2)
        );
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
