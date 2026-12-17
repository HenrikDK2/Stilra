//! The wait loop: snapshots of the watched runs and branch heads, and the first change.

use super::Options;
use super::source::{Run, Source};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const BRANCHES: [&str; 2] = ["staging", "dev"];
/// Consecutive failed polls tolerated after the first success before it is a real error.
const MAX_FAILURES: u32 = 3;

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
pub(super) enum Outcome {
    Changed(String),
    Timeout,
}

pub(super) fn watch(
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

#[cfg(test)]
mod tests {
    use super::*;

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
