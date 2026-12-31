#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{Companion, STABLE_UPTIME};
use std::{
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

fn exited(program: &str) -> Child {
    let mut child = Command::new(program)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.wait().unwrap();
    child
}

#[test]
fn lock_watcher_restarts_after_stable_uptime_across_multiple_crashes() {
    let mut lock = Companion::new("stilra-lock");
    let t0 = Instant::now();
    lock.child = Some(exited("false"));
    lock.started_at = Some(t0);

    let mut restarts = 0usize;
    let t1 = t0 + STABLE_UPTIME;
    lock.reap_with(t1, |companion| {
        restarts += 1;
        companion.child = Some(exited("false"));
        companion.started_at = Some(t1);
        Ok(())
    })
    .expect("first crash restarts");
    assert_eq!(restarts, 1);

    // A second crash after another stable uptime window must still restart, not permanently die.
    let t2 = t1 + STABLE_UPTIME;
    lock.reap_with(t2, |companion| {
        restarts += 1;
        companion.child = Some(exited("false"));
        companion.started_at = Some(t2);
        Ok(())
    })
    .expect("second crash after stable uptime must still restart");
    assert_eq!(restarts, 2);

    // A third crash after another stable uptime window keeps recovering.
    let t3 = t2 + STABLE_UPTIME;
    lock.reap_with(t3, |companion| {
        restarts += 1;
        companion.child = Some(exited("false"));
        companion.started_at = Some(t3);
        Ok(())
    })
    .expect("third crash after stable uptime must still restart");
    assert_eq!(restarts, 3);
}

#[test]
fn rapid_crash_loop_still_stops_after_one_retry() {
    let mut lock = Companion::new("stilra-lock");
    let t0 = Instant::now();
    lock.child = Some(exited("false"));
    lock.started_at = Some(t0);

    let mut restarts = 0usize;
    let t1 = t0 + Duration::from_secs(1);
    lock.reap_with(t1, |companion| {
        restarts += 1;
        companion.child = Some(exited("false"));
        companion.started_at = Some(t1);
        Ok(())
    })
    .expect("first rapid crash retries once");
    assert_eq!(restarts, 1);

    let t2 = t1 + Duration::from_secs(1);
    let err = lock.reap_with(t2, |_| panic!("second rapid crash must not fork-loop"));
    assert!(err.is_err());
    assert!(!lock.running());
}
