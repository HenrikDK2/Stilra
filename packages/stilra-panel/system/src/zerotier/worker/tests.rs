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

#[test]
fn lost_event_sources_never_stop_the_worker_and_are_retried_with_backoff() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let tries = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0)));
    let (bus, net) = (tries.clone(), tries.clone());
    let openers = Openers {
        units: Box::new(move |_| {
            bus.0.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::other("no system bus"))
        }),
        links: Box::new(move || {
            net.1.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::other("no netlink"))
        }),
    };
    let (published, seen) = mpsc::channel();
    let handle = spawn(move |snapshot| published.send(snapshot).is_ok(), openers).unwrap();
    seen.recv_timeout(Duration::from_secs(10)).unwrap();
    handle.send(Command::Watch(Watch::Open)).unwrap();
    handle.send(Command::Refresh).unwrap();
    seen.recv_timeout(Duration::from_secs(10))
        .expect("the worker still answers");

    std::thread::sleep(Duration::from_millis(1500));
    handle.send(Command::Refresh).unwrap();
    seen.recv_timeout(Duration::from_secs(10))
        .expect("and keeps answering while its sources are down");
    let (bus, net) = (
        tries.0.load(Ordering::SeqCst),
        tries.1.load(Ordering::SeqCst),
    );
    assert!(
        (2..=3).contains(&bus),
        "one retry after a second, not a loop: {bus}"
    );
    assert!((2..=3).contains(&net), "{net}");
}
