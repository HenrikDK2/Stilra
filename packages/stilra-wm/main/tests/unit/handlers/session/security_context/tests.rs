use std::{
    io::Write,
    os::{
        fd::{AsFd, OwnedFd},
        linux::net::SocketAddrExt,
        unix::net::{UnixListener, UnixStream},
    },
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use wm_dispatch_base::security_context::{BASE, Pending, listen_sandboxed, security_ready};
use wm_shell_model::listeners::Listener;

fn listener() -> UnixListener {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let name = format!(
        "stilra-security-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let address = std::os::unix::net::SocketAddr::from_abstract_name(name).unwrap();
    UnixListener::bind_addr(&address).unwrap()
}

#[stilra_unit::test]
fn connected_socket_cannot_be_registered_as_a_listener() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let (socket, mut peer) = UnixStream::pair().unwrap();
    let (close, _keep_open) = UnixStream::pair().unwrap();
    let mut pending = Pending {
        sockets: Some((socket.into(), close.into())),
        ..Default::default()
    };
    peer.write_all(b"ready").unwrap();

    listen_sandboxed(&mut state, &mut pending);

    assert!(state.shell.security.active.is_empty());
    assert_eq!(state.sync.poll.try_wait().unwrap(), None);
}

#[stilra_unit::test]
fn failed_close_watch_removes_the_listener_watch() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let socket = listener();
    let close = std::fs::File::open("/dev/null").unwrap();
    let mut pending = Pending {
        sockets: Some((socket.try_clone().unwrap().into(), close.into())),
        ..Default::default()
    };

    listen_sandboxed(&mut state, &mut pending);
    let _queued = UnixStream::connect_addr(&socket.local_addr().unwrap()).unwrap();

    assert!(state.shell.security.active.is_empty());
    assert_eq!(state.sync.poll.try_wait().unwrap(), None);
}

#[stilra_unit::test]
fn terminal_accept_error_removes_both_watches() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (display, mut state) = harness.into_parts();
    let (socket, mut peer) = UnixStream::pair().unwrap();
    let (close, keep_open) = UnixStream::pair().unwrap();
    // Keep duplicates alive: closing only the compositor's fd does not remove
    // an epoll watch while another fd names the same open file description.
    let _socket_copy = socket.try_clone().unwrap();
    let _close_copy = close.try_clone().unwrap();
    let fd: OwnedFd = socket.into();
    let socket = UnixListener::from(fd);
    state.sync.poll.watch(socket.as_fd(), BASE).unwrap();
    state.sync.poll.watch(close.as_fd(), BASE + 1).unwrap();
    state.shell.security.active.push(Listener {
        token: BASE,
        socket,
        close: close.into(),
        sandbox: Arc::new(wm_dispatch_base::security_context::sandbox(
            &mut Pending::default(),
        )),
    });
    peer.write_all(b"ready").unwrap();

    security_ready(&mut state, BASE, &mut display.handle()).unwrap();
    drop(keep_open);

    assert!(state.shell.security.active.is_empty());
    assert_eq!(state.sync.poll.try_wait().unwrap(), None);
}

#[stilra_unit::test]
fn valid_listener_accepts_clients_until_its_close_signal() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (display, mut state) = harness.into_parts();
    let socket = listener();
    let (close, keep_open) = UnixStream::pair().unwrap();
    let mut pending = Pending {
        sockets: Some((socket.try_clone().unwrap().into(), close.into())),
        ..Default::default()
    };
    listen_sandboxed(&mut state, &mut pending);
    let _queued = UnixStream::connect_addr(&socket.local_addr().unwrap()).unwrap();

    security_ready(&mut state, BASE, &mut display.handle()).unwrap();
    assert_eq!(state.shell.security.active.len(), 1);
    assert_eq!(state.sync.poll.try_wait().unwrap(), None);

    drop(keep_open);
    security_ready(&mut state, BASE + 1, &mut display.handle()).unwrap();
    assert!(state.shell.security.active.is_empty());
    assert_eq!(state.sync.poll.try_wait().unwrap(), None);
}
