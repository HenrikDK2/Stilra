#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]
use super::*;
use crate::Watch;
use std::{
    sync::mpsc::RecvTimeoutError,
    time::{Duration, Instant},
};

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

#[test]
fn lost_event_sources_never_stop_the_worker_and_are_retried_with_backoff() {
    const RETRY: Duration = Duration::from_millis(100);
    let ((bus, bus_tries), (net, net_tries)) = (mpsc::channel(), mpsc::channel());
    let openers = Openers {
        units: Box::new(move |_| {
            let _ = bus.send(Instant::now());
            Err(io::Error::other("no system bus"))
        }),
        links: Box::new(move || {
            let _ = net.send(Instant::now());
            Err(io::Error::other("no netlink"))
        }),
        first_retry: RETRY,
    };
    let (published, seen) = mpsc::channel();
    // The worker plans a retry from before the last attempt, which it may reach late. Only a
    // time from before the first one bounds them all.
    let start = Instant::now();
    let handle = spawn(move |snapshot| published.send(snapshot).is_ok(), openers).unwrap();
    seen.recv_timeout(Duration::from_secs(10)).unwrap();
    handle.send(Command::Watch(Watch::Open)).unwrap();
    handle.send(Command::Refresh).unwrap();
    seen.recv_timeout(Duration::from_secs(10))
        .expect("the worker still answers");

    for (name, tries) in [("bus", &bus_tries), ("netlink", &net_tries)] {
        let attempt = || tries.recv_timeout(Duration::from_secs(10)).expect(name);
        let (_first, second, third) = (attempt(), attempt(), attempt());
        assert!(second - start >= RETRY, "{name}: a retry without a wait");
        assert!(third - start >= 3 * RETRY, "{name}: no backoff");
    }
    handle.send(Command::Refresh).unwrap();
    seen.recv_timeout(Duration::from_secs(10))
        .expect("and keeps answering while its sources are down");
}
