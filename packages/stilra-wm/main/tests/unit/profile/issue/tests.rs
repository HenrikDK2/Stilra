use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};
use stilra_sys::event::Poll;
use wm::testing::internals::profile::issue::{hotkey, run_snapshot};
use wm_diagnostics_model::issue::Snapshot;
use wm_profile_glue::issue::{TOKEN, facts, finish, format_result};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("wm-issue-report-{tag}-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wait_for_token(poll: &Poll) -> u64 {
    let mut batch = [0u64; 16];
    let count = poll.wait_batch(&mut batch).unwrap();
    assert!(count >= 1, "poll must wake when report worker finishes");
    batch[..count]
        .iter()
        .copied()
        .find(|&token| token == TOKEN)
        .expect("issue report wakeup token must be delivered")
}

fn snapshot_in(home: PathBuf, logs: PathBuf, config: PathBuf, facts: &str) -> Snapshot {
    Snapshot {
        home,
        logs,
        config,
        now: SystemTime::now(),
        stamp: "2026-12-28-10.30".into(),
        facts: facts.into(),
    }
}

#[stilra_unit::test]
fn issue_report_worker_runs_off_thread_wakes_poll_and_bounds_concurrency() {
    assert!(wm::testing::internals::run::wake::owned(TOKEN));

    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    // Draining an idle worker is a safe no-op.
    finish(&mut state);
    assert!(!state.diagnostics.issue.in_flight());

    let root = TempDir::new("ok");
    let home = root.0.join("home");
    let logs = root.0.join("logs");
    let config = root.0.join("config");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(logs.join("hdr-report.txt"), "hdr: off\n").unwrap();

    let live_facts = facts(&state);
    state
        .diagnostics
        .issue
        .submit(
            &state.sync.poll,
            TOKEN,
            run_snapshot,
            snapshot_in(home.clone(), logs.clone(), config.clone(), &live_facts),
        )
        .unwrap();
    assert!(state.diagnostics.issue.in_flight());

    // Concurrent hotkey presses while in flight are ignored rather than spawning/queuing.
    hotkey(&mut state);
    assert!(state.diagnostics.issue.in_flight());

    assert_eq!(wait_for_token(&state.sync.poll), TOKEN);
    let worker = state.diagnostics.issue.background().unwrap();
    let mut results = Vec::new();
    worker.finished(&mut results);
    assert_eq!(
        results.len(),
        1,
        "only one report job may run while in_flight guards duplicates"
    );

    let path = results.pop().unwrap().expect("report zip should succeed");
    assert!(path.starts_with(&home));
    assert!(path.exists(), "created archive must exist on disk");
    let message = format_result(Ok(path));
    assert!(message.starts_with("Report saved: "));
    state.diagnostics.issue.settle();

    // After draining, a subsequent failing request completes asynchronously and reports an error.
    let bad_home = PathBuf::from("/dev/null/stilra-cannot-write");
    state
        .diagnostics
        .issue
        .submit(
            &state.sync.poll,
            TOKEN,
            run_snapshot,
            snapshot_in(bad_home, logs, config, &live_facts),
        )
        .unwrap();
    assert!(state.diagnostics.issue.in_flight());
    assert_eq!(wait_for_token(&state.sync.poll), TOKEN);

    let worker = state.diagnostics.issue.background().unwrap();
    assert!(
        stilra_sys::event::wait_readable(worker.as_fd(), Duration::from_secs(2)).unwrap(),
        "worker eventfd must remain readable until drained"
    );
    finish(&mut state);
    assert!(
        !state.diagnostics.issue.in_flight(),
        "finish must clear in_flight after draining the completed error"
    );
    assert!(
        !stilra_sys::event::wait_readable(
            state.diagnostics.issue.background().unwrap().as_fd(),
            Duration::ZERO,
        )
        .unwrap(),
        "finish must consume the eventfd readiness"
    );
}

#[stilra_unit::test]
fn issue_report_settles_through_wake_serve_and_publishes_zip() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    assert!(!state.diagnostics.issue.in_flight());

    let root = TempDir::new("settle");
    let home = root.0.join("home");
    let logs = root.0.join("logs");
    let config = root.0.join("config");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::create_dir_all(&config).unwrap();

    let live_facts = facts(&state);
    let poll = state.sync.poll.clone();
    state
        .diagnostics
        .issue
        .submit(
            &poll,
            TOKEN,
            run_snapshot,
            snapshot_in(home.clone(), logs, config, &live_facts),
        )
        .unwrap();
    assert!(state.diagnostics.issue.in_flight());

    let mut waits = 0;

    while state.diagnostics.issue.in_flight() {
        let token = match poll.try_wait().unwrap() {
            Some(token) => token,
            None => {
                waits += 1;
                assert!(waits <= 2_000, "issue report worker did not wake poll");
                let Some(token) = poll.wait_timeout(1).unwrap() else {
                    continue;
                };

                token
            }
        };

        if wm::testing::internals::run::wake::owned(token) {
            wm::testing::internals::run::wake::serve(&mut state, token, &poll, 60).unwrap();
        }
    }

    assert!(!state.diagnostics.issue.in_flight());
    let zips: Vec<_> = std::fs::read_dir(&home)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("stilra-report-") && name.ends_with(".zip"))
        })
        .collect();
    assert_eq!(zips.len(), 1, "settled report wrote {zips:?}");
}
