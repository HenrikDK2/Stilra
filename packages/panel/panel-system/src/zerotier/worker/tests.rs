use super::*;
use crate::zerotier::Watch;
use std::{sync::mpsc::RecvTimeoutError, time::Duration};

#[test]
fn the_worker_publishes_once_sleeps_and_ends_when_the_last_handle_drops() {
    let (published, seen) = mpsc::channel();
    let handle = watch(move |snapshot| published.send(snapshot).is_ok()).unwrap();
    let first = seen.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(!first.visible, "journeys never contact the host service");
    assert_eq!(
        seen.recv_timeout(Duration::from_millis(500)).unwrap_err(),
        RecvTimeoutError::Timeout,
        "an idle worker publishes nothing"
    );
    handle.send(Command::Watch(Watch::Open)).unwrap();
    drop(handle);
    // The closure, and with it the sender, is dropped when the thread ends.
    assert_eq!(
        seen.recv_timeout(Duration::from_secs(10)).unwrap_err(),
        RecvTimeoutError::Disconnected
    );
}
