//! Wrapper arguments; the selected revision remains the owner of stress options.

use crate::common::Result;

pub(super) const USAGE: &str =
    "usage: bench-stress-ref REF [--runs N] [-- STRESS_ARGS...] (the runner owns --out)";

#[derive(Debug, PartialEq)]
pub(super) struct Options {
    pub reference: String,
    pub runs: usize,
    pub stress: Vec<String>,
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
        stress: Vec::new(),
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
            "--" => {
                options.stress = rest.cloned().collect();
                break;
            }
            _ => return Err(format!("unexpected argument {flag:?}; {USAGE}")),
        }
    }
    if options
        .stress
        .iter()
        .any(|arg| arg == "--out" || arg.starts_with("--out="))
    {
        return Err("--out is reserved for the stress runner".into());
    }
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
                stress: args(&["--size", "a b;$x"]),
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
