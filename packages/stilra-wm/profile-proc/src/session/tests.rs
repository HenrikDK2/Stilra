#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use std::os::unix::net::UnixListener;
use stilra_os_files::file_tree::Stage;

// Under /tmp, not TMPDIR: a long TMPDIR would push the sockets past SUN_LEN.
fn runtime(tag: &str) -> Stage {
    Stage::with_prefix(
        Path::new("/tmp"),
        &format!(".stilra-profile-session-{tag}-"),
    )
    .unwrap()
}

#[test]
fn paths_follow_python_naming() {
    let session = Session::with("wayland-1".into(), "/run/user/1000".into()).unwrap();
    assert_eq!(
        session.profile,
        PathBuf::from("/run/user/1000/wayland-1.profile")
    );
    // hashlib.sha256(b"/run/user/1000/wayland-1").hexdigest()[:12]
    let key = &stilra_os_api::sha256::hex(b"/run/user/1000/wayland-1")[..12];
    assert_eq!(
        session.control,
        PathBuf::from(format!("/run/user/1000/profile-{key}.sock"))
    );
    assert!(Session::with(String::new(), "/run".into()).is_err());
}

#[test]
fn exchange_reads_reply_and_credentials() {
    let stage = runtime("exchange");
    let root = stage.path();
    let session = Session::with("wl".into(), root.to_string_lossy().into_owned()).unwrap();
    let compositor = UnixDatagram::bind(&session.profile).unwrap();
    let replies = std::thread::spawn(move || {
        for reply in [&b"ok 42"[..], b"busy"] {
            let mut buffer = [0; 64];
            let (_, peer) = compositor.recv_from(&mut buffer).unwrap();
            compositor
                .send_to(reply, peer.as_pathname().unwrap())
                .unwrap();
        }
    });

    let (pid, message) = session.exchange("rolling 0 /x", None).unwrap();
    assert_eq!(
        (pid, message.as_str()),
        (i64::from(std::process::id()), "42")
    );
    let error = session.request("start", None).unwrap_err();
    assert_eq!(error.to_string(), "compositor profile start: busy");
    replies.join().unwrap();
    // The private reply directory is gone.
    assert!(host::names(root).iter().all(|name| !name.starts_with("pf")));
}

#[test]
fn lock_control_and_components() {
    let stage = runtime("lock");
    let root = stage.path();
    let session = Session::with("wl".into(), root.to_string_lossy().into_owned()).unwrap();
    let held = session.acquire().unwrap();
    assert_eq!(
        session.acquire().unwrap_err().to_string(),
        "a profile is already active for this display"
    );
    drop(held);
    assert!(session.acquire().is_ok());
    assert_eq!(session.command_then("status", || None).unwrap(), None);

    let listener = UnixListener::bind(&session.control).unwrap();
    let server = std::thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        let mut command = Vec::new();
        client.read_to_end(&mut command).unwrap();
        assert_eq!(command, b"status\nten tabs");
        client.write_all(b"/state/profile\n").unwrap();
    });
    assert_eq!(
        session
            .command_then("status", || Some("ten tabs".into()))
            .unwrap()
            .as_deref(),
        Some("/state/profile")
    );
    server.join().unwrap();

    let _component = UnixDatagram::bind(root.join("wl.profile.77")).unwrap();
    fs::write(root.join("wl.profile.78"), b"").unwrap();
    assert_eq!(session.components().into_keys().collect::<Vec<_>>(), [77]);
}

#[test]
fn component_restart_cannot_claim_old_trace() {
    let stage = runtime("restart");
    let root = stage.path();
    let session = Session::with("wl".into(), root.display().to_string()).unwrap();
    let path = root.join("wl.profile.77");
    let server = UnixDatagram::bind(&path).unwrap();
    let worker = std::thread::spawn(move || {
        let (_, peer) = server.recv_from(&mut [0; 16]).unwrap();
        server.send_to(b"ok", peer.as_pathname().unwrap()).unwrap();
    });
    let pid = i64::from(std::process::id()) + 1;
    fs::write(root.join(format!("old-{pid}.trace.json")), "{}").unwrap();
    assert!(
        session
            .finish_component(pid, &path)
            .unwrap()
            .contains("changed")
    );
    worker.join().unwrap();
}

#[test]
fn sync_does_not_substitute_for_output_or_hide_a_failed_component() {
    let stage = runtime("coverage");
    let root = stage.path();
    let session = Session::with("wl".into(), root.display().to_string()).unwrap();
    let pid = i64::from(std::process::id());
    let live = root.join(format!("wl.profile.{pid}"));
    let unavailable = root.join(format!("wl.profile.{}", pid + 1));
    let server = UnixDatagram::bind(&live).unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let departing = UnixDatagram::bind(&unavailable).unwrap();
    let endpoints = session.components();
    drop(departing);
    fs::remove_file(unavailable).unwrap();

    let worker = std::thread::spawn(move || {
        for _ in 0..3 {
            let mut message = [0; 16];
            let (len, peer) = server.recv_from(&mut message).unwrap();
            assert_eq!(&message[..len], b"sync");
            server.send_to(b"ok", peer.as_pathname().unwrap()).unwrap();
        }
    });

    let path = root.join(format!("panel-{pid}.trace.json"));
    let missing = session.finish_components(&endpoints, root);
    assert_eq!(missing[&pid], "component returned no trace file");
    assert!(missing.contains_key(&(pid + 1)));
    fs::write(&path, []).unwrap();
    assert!(
        session
            .finish_components(&endpoints, root)
            .contains_key(&pid)
    );

    fs::write(&path, br#"{"traceEvents":[]}"#).unwrap();
    let failures = session.finish_components(&endpoints, root);
    assert_eq!(failures.into_keys().collect::<Vec<_>>(), [pid + 1]);
    worker.join().unwrap();
}
