use super::*;
use std::os::unix::net::UnixListener;

fn runtime(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "stilra-profile-session-{tag}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();

    path
}

#[test]
fn paths_follow_python_naming() {
    let session = Session::with("wayland-1".into(), "/run/user/1000".into()).unwrap();
    assert_eq!(
        session.profile,
        PathBuf::from("/run/user/1000/wayland-1.profile")
    );
    // hashlib.sha256(b"/run/user/1000/wayland-1").hexdigest()[:12]
    let key = &stilra_os::sha256::hex(b"/run/user/1000/wayland-1")[..12];
    assert_eq!(
        session.control,
        PathBuf::from(format!("/run/user/1000/profile-{key}.sock"))
    );
    assert!(Session::with(String::new(), "/run".into()).is_err());
}

#[test]
fn exchange_reads_reply_and_credentials() {
    let root = runtime("exchange");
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
    assert!(
        host::names(&root)
            .iter()
            .all(|name| !name.starts_with("pf"))
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn lock_control_and_components() {
    let root = runtime("lock");
    let session = Session::with("wl".into(), root.to_string_lossy().into_owned()).unwrap();
    let held = session.acquire().unwrap();
    assert_eq!(
        session.acquire().unwrap_err().to_string(),
        "a profile is already active for this display"
    );
    drop(held);
    assert!(session.acquire().is_ok());
    assert_eq!(session.command("status").unwrap(), None);

    let listener = UnixListener::bind(&session.control).unwrap();
    let server = std::thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        let mut command = Vec::new();
        client.read_to_end(&mut command).unwrap();
        assert_eq!(command, b"status");
        client.write_all(b"/state/profile\n").unwrap();
    });
    assert_eq!(
        session.command("status").unwrap().as_deref(),
        Some("/state/profile")
    );
    server.join().unwrap();

    let _component = UnixDatagram::bind(root.join("wl.profile.77")).unwrap();
    fs::write(root.join("wl.profile.78"), b"").unwrap();
    assert_eq!(session.components().into_keys().collect::<Vec<_>>(), [77]);
    let _ = fs::remove_dir_all(&root);
}
