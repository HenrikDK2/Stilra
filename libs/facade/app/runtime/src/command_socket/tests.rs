use super::*;
use std::io::Write;
use stilra_os_files::file_tree::Stage;

#[test]
fn command_accepted_at_overlay_expiry_is_delivered_once() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".osd-").unwrap();
    let path = stage.path().join("osd.sock");
    let mut owner = CommandSocket::claim(&path, "up").unwrap().unwrap();
    for cmd in ["down", "up"] {
        assert!(CommandSocket::claim(&path, cmd).unwrap().is_none());
    }
    for cmd in ["down", "up"] {
        assert!(owner.retire_if_idle().unwrap().is_continue());
        assert_eq!(owner.ready(LISTENER).unwrap().as_deref(), Some(cmd));
    }
    assert!(owner.retire_if_idle().unwrap().is_break());
    let mut successor = CommandSocket::claim(&path, "up").unwrap().unwrap();
    drop(owner);
    assert!(CommandSocket::claim(&path, "down").unwrap().is_none());
    assert_eq!(successor.ready(LISTENER).unwrap().as_deref(), Some("down"));
}

#[test]
fn partial_command_holds_the_overlay_until_eof() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".osd-").unwrap();
    let path = stage.path().join("osd.sock");
    let mut owner = CommandSocket::claim(&path, "up").unwrap().unwrap();
    let mut peer = UnixStream::connect(&path).unwrap();
    peer.write_all(b"do").unwrap();
    assert_eq!(owner.ready(LISTENER).unwrap(), None);
    assert!(owner.retire_if_idle().unwrap().is_continue());
    peer.write_all(b"wn").unwrap();
    drop(peer);
    assert_eq!(
        owner.ready(owner.generation).unwrap().as_deref(),
        Some("down")
    );
    assert!(owner.retire_if_idle().unwrap().is_break());
}

#[test]
fn pending_claim_never_blocks_shutdown_or_loses_the_path() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".osd-").unwrap();
    let path = stage.path().join("osd.sock");
    let mut owner = CommandSocket::claim(&path, "up").unwrap().unwrap();
    let guard = CommandSocket::guard(&path).unwrap();
    guard.lock().unwrap();
    assert!(matches!(
        owner.retire_if_idle().unwrap(),
        std::ops::ControlFlow::Continue(Some(_))
    ));
    assert!(path.exists());
    drop(guard);
    assert!(owner.retire_if_idle().unwrap().is_break());
    assert!(!path.exists());
}
