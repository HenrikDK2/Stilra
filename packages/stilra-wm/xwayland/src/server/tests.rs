use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};

#[test]
fn safe_socket_dir_meta_enforces_owner_and_sticky_bit() {
    let euid = 1000;
    assert!(safe_socket_dir_meta(0, 0o1777, euid));
    assert!(safe_socket_dir_meta(euid, 0o700, euid));
    assert!(safe_socket_dir_meta(euid, 0o755, euid));
    assert!(safe_socket_dir_meta(euid, 0o1777, euid));

    // Attacker-owned directory must be rejected regardless of mode.
    assert!(!safe_socket_dir_meta(1001, 0o1777, euid));
    assert!(!safe_socket_dir_meta(1001, 0o700, euid));

    // Group/world-writable without sticky bit must be rejected even if root/self-owned.
    assert!(!safe_socket_dir_meta(0, 0o777, euid));
    assert!(!safe_socket_dir_meta(0, 0o775, euid));
    assert!(!safe_socket_dir_meta(euid, 0o777, euid));
    assert!(!safe_socket_dir_meta(euid, 0o770, euid));
}

#[test]
fn open_verified_socket_dir_rejects_symlink_and_non_sticky_writable_dir() {
    let base = std::env::temp_dir().join(format!("stilra-x11-dir-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    fs::set_permissions(&base, fs::Permissions::from_mode(0o700)).unwrap();

    // 1. Symlinked .X11-unix must be rejected by O_NOFOLLOW | O_DIRECTORY.
    let target = base.join("attacker");
    fs::create_dir_all(&target).unwrap();
    let sockets = base.join(".X11-unix");
    symlink(&target, &sockets).unwrap();
    assert!(open_verified_socket_dir(&base).is_err());
    fs::remove_file(&sockets).unwrap();

    // 2. World-writable non-sticky .X11-unix must be rejected.
    fs::create_dir(&sockets).unwrap();
    fs::set_permissions(&sockets, fs::Permissions::from_mode(0o777)).unwrap();
    let err = open_verified_socket_dir(&base).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);

    // 3. Sticky 0o1777 .X11-unix owned by self is accepted.
    fs::set_permissions(&sockets, fs::Permissions::from_mode(0o1777)).unwrap();
    assert!(open_verified_socket_dir(&base).is_ok());

    let _ = fs::remove_dir_all(&base);
}

struct Peer;
impl wayland_server::backend::ClientData for Peer {}

/// Both listeners carry one token, so a batch can hold it twice when two X clients connect
/// at once through different sockets. The second start must leave the waiting clients alone.
#[test]
fn clients_of_both_listeners_in_one_batch_start_xwayland_once() {
    let base = std::env::temp_dir().join(format!("stilra-x11-batch-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    DirBuilder::new().mode(0o700).create(&base).unwrap();
    let mut server = Server::reserve(&base, &base, false).unwrap();
    let poll = Poll::new().unwrap();
    server.listen(&poll).unwrap();
    let path = base
        .join(".X11-unix")
        .join(format!("X{}", &server.display[1..]));
    let named = UnixStream::connect(&path).unwrap();
    let address = SocketAddr::from_abstract_name(path.as_os_str().as_bytes()).unwrap();
    let unnamed = UnixStream::connect_addr(&address).unwrap();
    let mut batch = [0; 64];
    assert_eq!(poll.wait_batch(&mut batch).unwrap(), 2);
    assert_eq!(batch[..2], [LISTENER, LISTENER]);

    let display = wayland_server::Display::<()>::new().unwrap();
    let signals = Signals::new().unwrap();
    // Any program will do: it rejects Xwayland's arguments and exits.
    let program: &'static Path = Box::leak(std::env::current_exe().unwrap().into_boxed_path());
    let launch = Launch {
        peer: std::sync::Arc::new(Peer),
        program,
        render_node: false,
        cursor: (String::new(), 24),
    };

    for _ in 0..2 {
        server
            .start(&poll, &signals, &mut display.handle(), &launch)
            .unwrap();
    }

    for listener in &server.listeners {
        assert!(listener.accept().is_ok(), "the client still waits");
    }
    drop((named, unnamed, server));
    let _ = fs::remove_dir_all(&base);
}

/// Xwayland can end while the event loop cannot take a descriptor. That must not end the
/// session, and X11 programs work again once it can.
#[test]
fn listeners_that_cannot_be_watched_are_watched_later() {
    let base = std::env::temp_dir().join(format!("stilra-x11-watch-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    DirBuilder::new().mode(0o700).create(&base).unwrap();
    let mut server = Server::reserve(&base, &base, false).unwrap();
    let poll = Poll::new().unwrap();
    // The kernel refuses to watch one descriptor twice.
    poll.watch(server.listeners[1].as_fd(), READY).unwrap();

    assert!(server.listen(&poll).is_err());
    assert_eq!(server.watched, [true, false]);
    assert!(server.listen(&poll).is_err());
    assert_eq!(server.watched, [true, false]);

    poll.unwatch(server.listeners[1].as_fd()).unwrap();
    server.listen(&poll).unwrap();
    assert_eq!(server.watched, [true; 2]);
    drop(server);
    let _ = fs::remove_dir_all(&base);
}
