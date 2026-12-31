#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use std::sync::mpsc;
use stilra_sys::event::Poll;

/// A monitor that is pulled out and plugged in again while the connectors are read may be
/// missed by that probe.
#[test]
fn news_during_a_probe_lead_to_one_more() {
    let mut probe = Probe::new().unwrap();
    let poll = Poll::new().unwrap();
    poll.watch(probe.as_fd(), 1).unwrap();
    let (release, slow) = mpsc::channel();
    let (count, probes) = mpsc::channel();
    let work = |count: &mpsc::Sender<()>| {
        let count = count.clone();
        move || count.send(()).unwrap()
    };
    let first = work(&count);
    probe
        .run(move || {
            slow.recv().unwrap();
            first();
        })
        .unwrap();

    for _ in 0..3 {
        probe.run(work(&count)).unwrap();
    }

    release.send(()).unwrap();
    poll.wait().unwrap();
    assert!(probe.finished().unwrap());
    assert!(probe.stale(), "it began before the news");

    probe.run(work(&count)).unwrap();
    poll.wait().unwrap();
    assert!(probe.finished().unwrap());
    assert!(!probe.stale());
    drop(count);
    assert_eq!(probes.iter().count(), 2);
}
