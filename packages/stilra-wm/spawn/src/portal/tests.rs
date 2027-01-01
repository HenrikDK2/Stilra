//! Private attachment failure must leave only a retry, never a degraded child.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]
use super::*;
use std::{
    io::Write,
    os::fd::{AsFd, OwnedFd},
    process::Stdio,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};
use stilra_sys::event::wait_readable;
use wayland_server::{
    Display,
    backend::{ClientId, DisconnectReason},
};

#[derive(Default)]
struct Peer {
    connected: AtomicUsize,
    disconnected: AtomicUsize,
}

impl ClientData for Peer {
    fn initialized(&self, _: ClientId) {
        self.connected.fetch_add(1, Ordering::Relaxed);
    }

    fn disconnected(&self, _: ClientId, _: DisconnectReason) {
        self.disconnected.fetch_add(1, Ordering::Relaxed);
    }
}

fn portal(peer: Arc<Peer>) -> Portal {
    let mut portal = Portal::new(1_000, peer).unwrap();
    portal.words = Some(vec!["cat".into()]);
    portal
}

fn waiting_child() -> (Launch, UnixStream) {
    let (input, writer) = UnixStream::pair().unwrap();
    let mut launch = Launch::new("cat");
    launch
        .command_mut()
        .stdin(OwnedFd::from(input))
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    (launch, writer)
}

#[test]
fn attachment_failure_starts_no_child_and_retries_once() {
    let peer = Arc::new(Peer::default());
    let mut portal = portal(peer.clone());
    let poll = Poll::new().unwrap();
    portal.watch(&poll).unwrap();
    let (launch, mut input) = waiting_child();
    let error = portal
        .spawn_with(launch, |_| {
            Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "attachment failed",
            ))
        })
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ConnectionAborted);
    assert_eq!(error.to_string(), "attachment failed");
    assert!(
        !portal.running(),
        "attachment failure must not launch a child"
    );
    assert!(input.write_all(b"probe").is_err(), "no child retains stdin");
    assert!(portal.pending);
    assert!(portal.busy());
    assert_eq!(peer.connected.load(Ordering::Relaxed), 0);
    assert!(wait_readable(portal.timer.as_fd(), Duration::from_secs(1)).unwrap());
    assert_eq!(poll.try_wait().unwrap(), Some(TOKEN));
    portal.fired().unwrap();
    assert!(!portal.busy());
    assert_eq!(poll.try_wait().unwrap(), None);

    let display = Display::<()>::new().unwrap();
    let (launch, _input) = waiting_child();
    portal.spawn(launch, &mut display.handle()).unwrap();
    assert!(portal.running());
    assert!(portal.child.as_mut().unwrap().try_wait().unwrap().is_none());
    assert!(!portal.pending);
    assert_eq!(peer.connected.load(Ordering::Relaxed), 1);
    portal.ready();
    assert_eq!(portal.backoff, FIRST_BACKOFF);
    assert_eq!(poll.try_wait().unwrap(), None);
}

#[test]
fn exec_failures_disconnect_the_attached_client() {
    let executable = std::env::current_exe().unwrap();
    let missing = executable.with_file_name(format!("missing-wm-portal-{}", std::process::id()));
    assert!(!missing.exists());

    for (program, retry) in [
        (missing.as_path(), false),
        (executable.parent().unwrap(), true),
    ] {
        let peer = Arc::new(Peer::default());
        let mut portal = portal(peer.clone());
        let mut display = Display::<()>::new().unwrap();
        let error = portal
            .spawn(Launch::new(program), &mut display.handle())
            .unwrap_err();
        assert_eq!(error.kind() == io::ErrorKind::NotFound, !retry);
        assert!(!portal.running());
        assert_eq!(portal.pending, retry);
        assert_eq!(portal.words.is_some(), retry);
        assert_eq!(peer.connected.load(Ordering::Relaxed), 1);
        // A sibling test's fork can briefly hold a copy of the peer descriptor
        // until its own exec closes it, so the hangup may arrive a moment late.
        let deadline = Instant::now() + Duration::from_secs(5);
        while peer.disconnected.load(Ordering::Relaxed) == 0 && Instant::now() < deadline {
            display.dispatch_clients(&mut ()).unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(peer.disconnected.load(Ordering::Relaxed), 1);
    }
}

#[test]
fn stop_ends_the_child_before_the_connection_closes() {
    let peer = Arc::new(Peer::default());
    let mut portal = portal(peer.clone());
    let display = Display::<()>::new().unwrap();
    let (launch, mut input) = waiting_child();
    portal.spawn(launch, &mut display.handle()).unwrap();

    portal.stop();

    assert!(!portal.busy());
    assert!(input.write_all(b"probe").is_err(), "the child is gone");
    assert_eq!(peer.disconnected.load(Ordering::Relaxed), 0);
}
