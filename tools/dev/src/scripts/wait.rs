//! `wait [--max-minutes N] [--until-file PATH]`: the approved blocking wait for the lead. Blocks in
//! the foreground until a watched run on `staging` or `dev` changes (every queued or in-progress
//! run of any workflow, plus the newest run per workflow per branch: status or conclusion change,
//! or a new run), origin/dev or origin/staging moves, or the file appears; prints one line saying
//! which run (workflow, branch, sha, conclusion). Timeout prints
//! `wait: timeout` and exits 0; only a real error exits non-zero.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

const BRANCHES: [&str; 2] = ["staging", "dev"];
const DEFAULT_MINUTES: u64 = 10;
const MAX_MINUTES: u64 = 20;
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

/// One Actions run.
#[derive(Debug, Clone, PartialEq)]
struct Run {
    id: String,
    workflow: String,
    branch: String,
    sha: String,
    status: String,
    conclusion: String,
}

/// What `wait` watches; `gh` and `git` live behind it so tests use a fake.
trait Source {
    /// Recent Actions runs of all branches, newest first (one API call).
    fn runs(&mut self) -> Result<Vec<Run>, String>;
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

fn parse_runs(text: &str) -> Vec<Run> {
    text.lines()
        .filter_map(|line| {
            let mut f = line.split('\t').map(str::to_string);
            Some(Run {
                id: f.next()?,
                workflow: f.next()?,
                branch: f.next()?,
                sha: f.next()?,
                status: f.next()?,
                conclusion: f.next()?,
            })
        })
        .collect()
}

impl Source for Real {
    fn runs(&mut self) -> Result<Vec<Run>, String> {
        let url = "repos/HenrikDK2/Stilra/actions/runs?per_page=100";
        let jq = r#".workflow_runs[] | [.id, .name, .head_branch, .head_sha[0:7], .status, (.conclusion // "none")] | @tsv"#;
        Ok(parse_runs(&capture("gh", &["api", url, "--jq", jq])?))
    }

    fn remote_head(&mut self, branch: &str) -> Result<String, String> {
        let name = format!("refs/heads/{branch}");
        let out = capture("git", &["ls-remote", "origin", &name])?;
        Ok(out.split_whitespace().next().unwrap_or("").to_string())
    }
}

type Snapshot = BTreeMap<String, String>;

/// Watched runs: every unfinished run on a watched branch, plus the newest run per workflow
/// per branch. `runs` is newest first.
fn watched(runs: &[Run]) -> Snapshot {
    let mut seen = std::collections::BTreeSet::new();
    let mut shot = Snapshot::new();
    for run in runs
        .iter()
        .filter(|r| BRANCHES.contains(&r.branch.as_str()))
    {
        let newest = seen.insert((run.workflow.clone(), run.branch.clone()));
        if newest || run.status != "completed" {
            shot.insert(
                format!("{} {} #{}", run.workflow, run.branch, run.id),
                format!("{} {} {}", run.sha, run.status, run.conclusion),
            );
        }
    }
    shot
}

fn snapshot(source: &mut dyn Source) -> Result<Snapshot, String> {
    let mut shot = watched(&source.runs()?);
    for branch in BRANCHES {
        shot.insert(format!("origin/{branch}"), source.remote_head(branch)?);
    }
    Ok(shot)
}

/// The first difference from the start (changed, new or vanished entry), as one line.
fn change(start: &Snapshot, now: &Snapshot) -> Option<String> {
    let changed = start.iter().find_map(|(key, old)| match now.get(key) {
        Some(new) if new == old => None,
        Some(new) => Some(format!("{key}: {old} -> {new}")),
        None => Some(format!("{key}: {old} -> superseded")),
    });
    changed.or_else(|| {
        now.iter()
            .find(|(key, _)| !start.contains_key(*key))
            .map(|(key, new)| format!("{key}: new -> {new}"))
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

    fn run(id: &str, wf: &str, branch: &str, status: &str, conc: &str) -> Run {
        Run {
            id: id.into(),
            workflow: wf.into(),
            branch: branch.into(),
            sha: "abc1234".into(),
            status: status.into(),
            conclusion: conc.into(),
        }
    }

    /// Serves scripted answers: each poll pops the next state, the last one repeats.
    struct Fake {
        states: Vec<(Vec<Run>, &'static str)>,
        poll: usize,
        fail_from: Option<usize>,
    }

    impl Fake {
        fn state(&self) -> &(Vec<Run>, &'static str) {
            &self.states[self.poll.min(self.states.len() - 1)]
        }
    }

    impl Source for Fake {
        fn runs(&mut self) -> Result<Vec<Run>, String> {
            if self.fail_from.is_some_and(|n| self.poll >= n) {
                return Err("gh failed".into());
            }
            Ok(self.state().0.clone())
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

    fn fake(states: Vec<(Vec<Run>, &'static str)>) -> Fake {
        Fake {
            states,
            poll: 0,
            fail_from: None,
        }
    }

    fn ci(status: &str, conc: &str) -> Vec<Run> {
        vec![run("1", "CI", "dev", status, conc)]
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
            Duration::from_secs(1200)
        );
        assert!(parse(&args(&["--max-minutes", "x"])).is_err());
        assert!(parse(&args(&["--max-minutes"])).is_err());
        assert!(parse(&args(&["--bogus"])).is_err());
    }

    fn go(src: &mut Fake, ms: u64) -> Result<Outcome, String> {
        watch(src, &quick(ms), Duration::from_millis(1), |d| {
            std::thread::sleep(d)
        })
    }

    #[test]
    fn watched_keeps_unfinished_and_newest_per_workflow() {
        let runs = vec![
            run("5", "CI", "dev", "queued", "none"),
            run("4", "Fast", "dev", "completed", "success"),
            run("3", "CI", "dev", "in_progress", "none"),
            run("2", "CI", "dev", "completed", "failure"),
            run("9", "CI", "feature", "queued", "none"),
        ];
        let keys: Vec<_> = watched(&runs).into_keys().collect();
        assert_eq!(keys, ["CI dev #3", "CI dev #5", "Fast dev #4"]);
    }

    #[test]
    fn change_covers_status_new_and_vanished_runs() {
        let a = watched(&[run("1", "CI", "dev", "in_progress", "none")]);
        assert_eq!(change(&a, &a), None);
        let done = watched(&[run("1", "CI", "dev", "completed", "success")]);
        assert_eq!(
            change(&a, &done).unwrap(),
            "CI dev #1: abc1234 in_progress none -> abc1234 completed success"
        );
        let newer = watched(&[
            run("2", "Fast", "dev", "queued", "none"),
            run("1", "CI", "dev", "in_progress", "none"),
        ]);
        assert_eq!(
            change(&a, &newer).unwrap(),
            "Fast dev #2: new -> abc1234 queued none"
        );
        assert!(
            change(&a, &Snapshot::new())
                .unwrap()
                .ends_with("superseded")
        );
    }

    #[test]
    fn older_run_or_other_workflow_completing_wakes() {
        let before = vec![
            run("3", "CI", "dev", "queued", "none"),
            run("2", "Fast", "dev", "in_progress", "none"),
        ];
        let after = vec![
            run("3", "CI", "dev", "queued", "none"),
            run("2", "Fast", "dev", "completed", "success"),
        ];
        let mut src = fake(vec![(before.clone(), "s1"), (before, "s1"), (after, "s1")]);
        let Outcome::Changed(text) = go(&mut src, 5000).unwrap() else {
            panic!("timeout")
        };
        assert!(text.starts_with("Fast dev #2") && text.ends_with("completed success"));
    }

    #[test]
    fn run_status_change_returns() {
        let mut src = fake(vec![
            (ci("queued", "none"), "s1"),
            (ci("queued", "none"), "s1"),
            (ci("completed", "success"), "s1"),
        ]);
        assert_eq!(
            go(&mut src, 5000).unwrap(),
            Outcome::Changed("CI dev #1: abc1234 queued none -> abc1234 completed success".into())
        );
    }

    #[test]
    fn branch_move_returns() {
        let mut src = fake(vec![
            (ci("queued", "none"), "s1"),
            (ci("queued", "none"), "s2"),
        ]);
        assert_eq!(
            go(&mut src, 5000).unwrap(),
            Outcome::Changed("origin/dev: s1 -> s2".into())
        );
    }

    #[test]
    fn quiet_run_times_out() {
        let mut src = fake(vec![(ci("queued", "none"), "s1")]);
        assert_eq!(go(&mut src, 10).unwrap(), Outcome::Timeout);
    }

    #[test]
    fn parses_tsv_runs() {
        let got = parse_runs("7\tPublish tools\tdev\tabc1234\tcompleted\tsuccess\nbad");
        assert_eq!(
            got,
            [run("7", "Publish tools", "dev", "completed", "success")]
        );
    }

    #[test]
    fn file_appearing_returns() {
        let path = std::env::temp_dir().join(format!("stilra-wait-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut src = fake(vec![(ci("queued", "none"), "s1")]);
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
        let mut src = fake(vec![(ci("queued", "none"), "s1")]);
        src.fail_from = Some(1);
        let out = watch(&mut src, &quick(5000), Duration::from_millis(1), |_| {});
        assert_eq!(out.unwrap_err(), "gh failed");
        let mut src = fake(vec![(ci("queued", "none"), "s1")]);
        src.fail_from = Some(0);
        assert!(watch(&mut src, &quick(5000), Duration::ZERO, |_| {}).is_err());
    }
}
