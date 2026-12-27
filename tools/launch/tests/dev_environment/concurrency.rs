//! Publication and lock-lifetime regressions with deterministic command boundaries.

use crate::launch_case::term;
use crate::support::{CWD_COMMAND, EnvironmentCase, Run};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

#[test]
fn two_cold_callers_share_one_generation() {
    let e = EnvironmentCase::new();
    let children: Vec<_> = (0..2)
        .map(|_| e.start(&[], Run::new().mode("delay")))
        .collect();
    let results: Vec<_> = children.into_iter().map(|c| e.finish(c, 5)).collect();
    assert!(results.iter().all(|r| r.status.code() == Some(0)));
    assert_eq!(results[0].stdout, results[1].stdout);
    assert_eq!(e.count("print-dev-env"), 1);
}

#[test]
fn key_change_does_not_delete_a_newer_generation() {
    let e = EnvironmentCase::new();
    let older = e.start(&[], Run::new().mode("delay"));
    e.await_event("print-dev-env");
    e.case.write("nix/a.nix", "42");
    let newer = e.start(&[], Run::new());
    let (first, second) = (e.finish(older, 5), e.finish(newer, 5));
    assert_eq!(
        [first.status.code(), second.status.code()],
        [Some(0), Some(0)]
    );
    let published = String::from_utf8_lossy(&second.stdout).trim().to_string();
    assert!(Path::new(&published).is_file());
    assert_eq!(e.success(&[], Run::new()), published);
    assert_eq!(e.count("print-dev-env"), 2);
}

#[test]
fn caller_execution_does_not_hold_the_preparation_lock() {
    let e = EnvironmentCase::new();
    let started = e.case.path("caller-started");
    let release = e.case.path("caller-release");
    let code = format!(
        ": > '{}'; while [ ! -e '{}' ]; do :; done",
        started.display(),
        release.display()
    );
    let caller = e.start(
        &["/bin/sh", "-c", &code],
        Run::new().env("DEV_TEST_SHELL_PATH", "/no-host-flock"),
    );
    let deadline = Instant::now() + Duration::from_secs(2);
    while !started.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(started.exists());
    let second = e.finish(e.start(&CWD_COMMAND, Run::new()), 2);
    fs::write(&release, "").unwrap();
    let first = e.finish(caller, 5);
    assert_eq!(
        [first.status.code(), second.status.code()],
        [Some(0), Some(0)]
    );
    assert_eq!(e.count("print-dev-env"), 1);
}

#[test]
fn signal_removes_attempt_files_and_releases_the_lock() {
    let e = EnvironmentCase::new();
    let child = e.start(&[], Run::new().mode("hold"));
    e.await_event("print-dev-env");
    term(child.0.id());
    let result = e.finish_cancelled(child, 2);
    assert!(!result.status.success());
    e.assert_no_attempt_files();
    assert!(e.published().is_empty());
    e.success(&[], Run::new());
}

fn cancel_uncooperative_child(mode: &str, action: &str) {
    let e = EnvironmentCase::new();
    let child = e.start(&[], Run::new().mode(mode));
    e.await_event(action);
    term(child.0.id());
    let result = e.finish_cancelled(child, 2);
    assert!(!result.status.success());
    e.assert_no_attempt_files();
    assert!(
        e.events()
            .iter()
            .all(|event| event.get("lock_inherited").as_bool() == Some(false))
    );
    e.success(&[], Run::new());
}

#[test]
fn nix_ignoring_term_cannot_retain_the_lock() {
    cancel_uncooperative_child("ignore-term", "print-dev-env");
}

#[test]
fn prep_ignoring_term_cannot_retain_the_lock() {
    cancel_uncooperative_child("prep-ignore-term", "prep");
}

#[test]
fn cancelled_waiter_does_not_wait_for_or_stop_the_owner() {
    let e = EnvironmentCase::new();
    let mut owner = e.start(&[], Run::new().mode("hold"));
    e.await_event("print-dev-env");
    let waiter = e.start(&[], Run::new());
    std::thread::sleep(Duration::from_millis(100));
    term(waiter.0.id());
    assert!(!e.finish(waiter, 2).status.success());
    assert!(owner.0.try_wait().unwrap().is_none());
    term(owner.0.id());
    e.finish_cancelled(owner, 5);
    e.assert_no_attempt_files();
    e.success(&[], Run::new());
}
