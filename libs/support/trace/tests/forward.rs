//! Forwarding to a mix of live and stale profile sockets.
use std::{fs, os::unix::net::UnixDatagram};
use stilra_trace::profile::forward_components;
#[test]
fn forward_reports_failed_peer_and_delivers_to_live_peer() {
    let dir = stilra_test::Sandbox::new("forward");
    fs::write(dir.join("server.1"), []).unwrap();
    let peer = UnixDatagram::bind(dir.join("server.2")).unwrap();
    peer.set_nonblocking(true).unwrap();
    let error = forward_components(&dir.join("server"), "dump").unwrap_err();
    assert!(error.to_string().contains("server.1"));
    let mut buf = [0; 16];
    let len = peer.recv(&mut buf).unwrap();
    assert_eq!(&buf[..len], b"dump");
}
