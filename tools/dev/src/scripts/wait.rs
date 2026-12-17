//! `wait [--max-minutes N] [--until-file PATH]`: the approved blocking wait for the lead. Blocks in
//! the foreground until a watched run on `staging` or `dev` changes (every queued or in-progress
//! run of any workflow, plus the newest run per workflow per branch: status or conclusion change,
//! or a new run), origin/dev or origin/staging moves, or the file appears; prints one line saying
//! which run (workflow, branch, sha, conclusion). Timeout prints
//! `wait: timeout` and exits 0; only a real error exits non-zero.

mod source;
mod watch;

use source::Real;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;
use watch::{Outcome, watch};

const DEFAULT_MINUTES: u64 = 10;
const MAX_MINUTES: u64 = 20;
const POLL: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq)]
struct Options {
    max: Duration,
    until_file: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut minutes = DEFAULT_MINUTES;
    let mut until_file = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) => (flag, Some(value.to_string())),
            None => (arg.as_str(), None),
        };
        let mut value = || inline.clone().or_else(|| iter.next().cloned());
        match flag {
            "--max-minutes" => {
                let text = value().ok_or("--max-minutes needs a number")?;
                minutes = text
                    .parse()
                    .map_err(|_| format!("bad --max-minutes {text:?}"))?;
            }
            "--until-file" => {
                until_file = Some(value().ok_or("--until-file needs a path")?.into());
            }
            _ => return Err(format!("unknown argument {arg:?}")),
        }
    }
    Ok(Options {
        max: Duration::from_secs(minutes.min(MAX_MINUTES) * 60),
        until_file,
    })
}

pub fn run(args: &[String]) -> ExitCode {
    let options = match parse(args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("wait: {error}\nusage: wait [--max-minutes N] [--until-file PATH]");
            return ExitCode::FAILURE;
        }
    };
    match watch(&mut Real, &options, POLL, std::thread::sleep) {
        Ok(Outcome::Changed(text)) => println!("wait: {text}"),
        Ok(Outcome::Timeout) => println!("wait: timeout"),
        Err(error) => {
            eprintln!("wait: {error}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_defaults_flags_and_cap() {
        assert_eq!(
            parse(&[]).unwrap(),
            Options {
                max: Duration::from_secs(600),
                until_file: None
            }
        );
        let got = parse(&args(&["--max-minutes", "3", "--until-file=x"])).unwrap();
        assert_eq!(
            got,
            Options {
                max: Duration::from_secs(180),
                until_file: Some("x".into())
            }
        );
        assert_eq!(
            parse(&args(&["--max-minutes=99"])).unwrap().max,
            Duration::from_secs(1200)
        );
        assert!(parse(&args(&["--max-minutes", "x"])).is_err());
        assert!(parse(&args(&["--max-minutes"])).is_err());
        assert!(parse(&args(&["--bogus"])).is_err());
    }
}
