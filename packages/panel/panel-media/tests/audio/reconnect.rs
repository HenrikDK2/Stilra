use super::pulse::*;
use panel_media::{AudioCommand, Change, Media};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixListener;
use std::time::Duration;
use stilra_test::Sandbox;

/// Server restarts: the widget hides on hangup and returns when the socket reappears.
/// The socket directory is missing at start, as when PipeWire starts after the panel.
#[test]
fn pulse_reconnect() {
    let sandbox = Sandbox::new("panel-media-reconnect");
    let runtime = sandbox.path();
    let socket = runtime.join("pulse/native");

    let mut media = Media::connect(None, Some(&socket));
    assert!(!media.audio().available);
    assert_eq!(
        media.fds().count(),
        1,
        "absent server: only the watch is armed"
    );
    let watch = media.fds().next().unwrap().fd.as_raw_fd();

    // Server appears after the panel started.
    std::fs::create_dir(runtime.join("pulse")).unwrap();
    let listener = UnixListener::bind(&socket).unwrap();
    assert!(media.dispatch(watch).is_empty());
    let mut pulse = Script(listener.accept().unwrap().0);
    pulse
        .0
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let fd = media.fds().next().unwrap().fd.as_raw_fd();
    let sinks = output(1, "analog", 65536, false);
    handshake(&mut media, &mut pulse, fd, "analog", &sinks);
    assert!(media.audio().available);

    // Server dies: hangup hides the widget; nothing but the watch stays registered.
    drop(pulse);
    drop(listener);
    std::fs::remove_file(&socket).unwrap();
    assert_eq!(media.dispatch(fd), [Change::Audio]);
    assert!(!media.audio().available);
    assert!(media.audio().default_sink().is_none());
    assert!(media.audio_command(AudioCommand::Mute(true)).is_err());
    assert_eq!(media.fds().count(), 1, "down: no client socket, no timer");
    let watch = media.fds().next().unwrap().fd.as_raw_fd();

    // Unrelated files in the directory neither reconnect nor report changes.
    std::fs::write(runtime.join("pulse/other"), b"").unwrap();
    assert!(media.dispatch(watch).is_empty());
    assert_eq!(media.fds().count(), 1);

    // Server restarts with different state: the connection resyncs.
    let listener = UnixListener::bind(&socket).unwrap();
    assert!(media.dispatch(watch).is_empty());
    let mut pulse = Script(listener.accept().unwrap().0);
    pulse
        .0
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let fd = media.fds().next().unwrap().fd.as_raw_fd();
    let sinks = output(4, "hdmi", 21000, true);
    handshake(&mut media, &mut pulse, fd, "hdmi", &sinks);
    assert!(media.audio().available);
    assert_eq!(media.audio().default_sink().unwrap().index, 4);
    assert_eq!(media.audio().default_sink().unwrap().volume, [21000, 21000]);
    assert_eq!(media.fds().count(), 2, "client socket plus watch");
}
