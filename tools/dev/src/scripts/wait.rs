//! `wait [--max-minutes N] [--until-file PATH]`: the approved blocking wait for the lead. Blocks in
//! the foreground until the newest CI run on `staging` or `dev` changes, origin/dev or
//! origin/staging moves, or the file appears; prints one line saying which. Timeout prints
//! `wait: timeout` and exits 0; only a real error exits non-zero.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

const BRANCHES: [&str; 2] = ["staging", "dev"];
const DEFAULT_MINUTES: u64 = 10;
const MAX_MINUTES: u64 = 10;
const POLL: Duration = Duration::from_secs(60);
/// Consecutive failed polls tolerated after the first success before it is a real error.
const MAX_FAILURES: u32 = 3;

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

/// What `wait` watches; `gh` and `git` live behind it so tests use a fake.
trait Source {
    /// `id status conclusion` of the newest Actions run on the branch.
    fn newest_run(&mut self, branch: &str) -> Result<String, String>;
    /// The sha of `refs/heads/<branch>` on origin.
    fn remote_head(&mut self, branch: &str) -> Result<String, String>;
}

struct Real;

fn capture(program: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{program} failed: {}", err.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

impl Source for Real {
    fn newest_run(&mut self, branch: &str) -> Result<String, String> {
        let url = format!("repos/HenrikDK2/Stilra/actions/runs?branch={branch}&per_page=5");
        let jq = r#".workflow_runs[0] | "\(.id) \(.status) \(.conclusion)""#;
        capture("gh", &["api", &url, "--jq", jq])
    }

    fn remote_head(&mut self, branch: &str) -> Result<String, String> {
        let name = format!("refs/heads/{branch}");
        let out = capture("git", &["ls-remote", "origin", &name])?;
        Ok(out.split_whitespace().next().unwrap_or("").to_string())
    }
}

type Snapshot = BTreeMap<String, String>;

fn snapshot(source: &mut dyn Source) -> Result<Snapshot, String> {
    let mut shot = Snapshot::new();
    for branch in BRANCHES {
        shot.insert(format!("run {branch}"), source.newest_run(branch)?);
        shot.insert(format!("origin/{branch}"), source.remote_head(branch)?);
    }
    Ok(shot)
}

/// The first key whose value differs from the start, as a one-line description.
fn change(start: &Snapshot, now: &Snapshot) -> Option<String> {
    start.iter().find_map(|(key, old)| {
        let new = now.get(key)?;
        (new != old).then(|| format!("{key}: {old} -> {new}"))
    })
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Changed(String),
    Timeout,
}

fn watch(
    source: &mut dyn Source,
    options: &Options,
    poll: Duration,
    mut sleep: impl FnMut(Duration),
) -> Result<Outcome, String> {
    let file_ready = || options.until_file.as_ref().filter(|p| p.exists());
    let start = snapshot(source)?;
    let began = Instant::now();
    let mut failures = 0;
    loop {
        if let Some(path) = file_ready() {
            return Ok(Outcome::Changed(format!(
                "file appeared: {}",
                path.display()
            )));
        }
        let Some(left) = options
            .max
            .checked_sub(began.elapsed())
            .filter(|d| !d.is_zero())
        else {
            return Ok(Outcome::Timeout);
        };
        sleep(poll.min(left));
        match snapshot(source) {
            Ok(now) => {
                failures = 0;
                if let Some(text) = change(&start, &now) {
                    return Ok(Outcome::Changed(text));
                }
            }
            Err(error) => {
                failures += 1;
                if failures >= MAX_FAILURES {
                    return Err(error);
                }
            }
        }
    }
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

    /// Serves scripted answers: each poll pops the next state, the last one repeats.
    struct Fake {
        states: Vec<(&'static str, &'static str)>,
        poll: usize,
        fail_from: Option<usize>,
    }

    impl Fake {
        fn state(&self) -> (&'static str, &'static str) {
            self.states[self.poll.min(self.states.len() - 1)]
        }
    }

    impl Source for Fake {
        fn newest_run(&mut self, branch: &str) -> Result<String, String> {
            if self.fail_from.is_some_and(|n| self.poll >= n) {
                return Err("gh failed".into());
            }
            Ok(if branch == "dev" {
                self.state().0
            } else {
                "1 completed success"
            }
            .into())
        }

        fn remote_head(&mut self, branch: &str) -> Result<String, String> {
            let head = if branch == "dev" {
                self.state().1
            } else {
                "s0"
            };
            if branch == "dev" {
                self.poll += 1; // dev is the last source read of one snapshot
            }
            Ok(head.into())
        }
    }

    fn fake(states: &[(&'static str, &'static str)]) -> Fake {
        Fake {
            states: states.to_vec(),
            poll: 0,
            fail_from: None,
        }
    }

    fn quick(max_ms: u64) -> Options {
        Options {
            max: Duration::from_millis(max_ms),
            until_file: None,
        }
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
            Duration::from_secs(600)
        );
        assert!(parse(&args(&["--max-minutes", "x"])).is_err());
        assert!(parse(&args(&["--max-minutes"])).is_err());
        assert!(parse(&args(&["--bogus"])).is_err());
    }

    #[test]
    fn change_names_the_first_difference() {
        let a = Snapshot::from([("run dev".to_string(), "1 queued null".to_string())]);
        let b = Snapshot::from([("run dev".to_string(), "1 completed success".to_string())]);
        assert_eq!(change(&a, &a), None);
        assert_eq!(
            change(&a, &b).unwrap(),
            "run dev: 1 queued null -> 1 completed success"
        );
    }

    #[test]
    fn run_status_change_returns() {
        let mut src = fake(&[
            ("1 queued null", "s1"),
            ("1 queued null", "s1"),
            ("1 completed success", "s1"),
        ]);
        let out = watch(&mut src, &quick(5000), Duration::from_millis(1), |d| {
            std::thread::sleep(d)
        });
        assert_eq!(
            out.unwrap(),
            Outcome::Changed("run dev: 1 queued null -> 1 completed success".into())
        );
    }

    #[test]
    fn branch_move_returns() {
        let mut src = fake(&[("1 queued null", "s1"), ("1 queued null", "s2")]);
        let out = watch(&mut src, &quick(5000), Duration::from_millis(1), |d| {
            std::thread::sleep(d)
        });
        assert_eq!(
            out.unwrap(),
            Outcome::Changed("origin/dev: s1 -> s2".into())
        );
    }

    #[test]
    fn quiet_run_times_out() {
        let mut src = fake(&[("1 queued null", "s1")]);
        let out = watch(&mut src, &quick(10), Duration::from_millis(1), |d| {
            std::thread::sleep(d)
        });
        assert_eq!(out.unwrap(), Outcome::Timeout);
    }

    #[test]
    fn file_appearing_returns() {
        let path = std::env::temp_dir().join(format!("stilra-wait-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut src = fake(&[("1 queued null", "s1")]);
        let options = Options {
            max: Duration::from_secs(5),
            until_file: Some(path.clone()),
        };
        let target = path.clone();
        let out = watch(&mut src, &options, Duration::from_millis(1), move |_| {
            std::fs::write(&target, "x").unwrap();
        });
        let _ = std::fs::remove_file(&path);
        assert!(matches!(out.unwrap(), Outcome::Changed(t) if t.starts_with("file appeared")));
    }

    #[test]
    fn repeated_poll_failures_are_an_error_but_the_first_failure_is_too() {
        let mut src = fake(&[("1 queued null", "s1")]);
        src.fail_from = Some(1);
        let out = watch(&mut src, &quick(5000), Duration::from_millis(1), |_| {});
        assert_eq!(out.unwrap_err(), "gh failed");
        let mut src = fake(&[("1 queued null", "s1")]);
        src.fail_from = Some(0);
        assert!(watch(&mut src, &quick(5000), Duration::ZERO, |_| {}).is_err());
    }
}
