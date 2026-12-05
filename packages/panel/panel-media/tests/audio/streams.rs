use super::pulse::*;
use panel_media::{AudioCommand, Change, Media};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixListener;
use std::time::Duration;
use stilra_test::Sandbox;

/// Streams appear, get volume and mute set, and disappear.
#[test]
fn pulse_streams() {
    let sandbox = Sandbox::new("panel-media-streams");
    let path = sandbox.join("native");
    let listener = UnixListener::bind(&path).unwrap();
    let mut media = Media::connect(None, Some(&path));
    let fd = media.fds().next().unwrap().fd.as_raw_fd();
    let mut pulse = Script(listener.accept().unwrap().0);
    pulse
        .0
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    handshake(
        &mut media,
        &mut pulse,
        fd,
        "analog",
        &output(1, "analog", 65536, false),
    );
    assert_eq!(media.audio().streams[0].label, "Browser");
    assert_eq!(media.audio().streams[0].icon.as_deref(), Some("firefox"));

    // A second stream appears; its volume and mute are set; both streams then disappear.
    pulse.send(66, u32::MAX, &[num(0x2), num(4)].concat());
    media.dispatch(fd);
    let (tag, _) = pulse.request(30);
    let both = [
        stream(3, "Browser", "firefox", 32768, false),
        stream(4, "Player", "mpv", 65536, false),
    ]
    .concat();
    pulse.send(2, tag, &both);
    assert_eq!(media.dispatch(fd), [Change::Audio]);
    assert_eq!(media.audio().streams.len(), 2);
    assert_eq!(media.audio().streams[1].label, "Player");

    for (command, code, data) in [
        (
            AudioCommand::StreamVolume {
                index: 4,
                volume: 20000,
            },
            37,
            [num(4), volume(20000)].concat(),
        ),
        (
            AudioCommand::StreamMute {
                index: 4,
                mute: true,
            },
            69,
            [num(4), b"1".to_vec()].concat(),
        ),
    ] {
        media.audio_command(command).unwrap();
        let (tag, args) = pulse.request(code);
        assert_eq!(args, data);
        pulse.send(2, tag, &[]);
    }

    pulse.send(66, u32::MAX, &[num(0x2), num(4)].concat());
    media.dispatch(fd);
    let (tag, _) = pulse.request(30);
    pulse.send(2, tag, &stream(3, "Browser", "firefox", 32768, true));
    assert_eq!(media.dispatch(fd), [Change::Audio]);
    assert_eq!(media.audio().streams.len(), 1);
    assert!(media.audio().streams[0].muted);
    let gone = AudioCommand::StreamMute {
        index: 4,
        mute: false,
    };

    assert!(media.audio_command(gone).is_err());

    pulse.send(66, u32::MAX, &[num(0x12), num(3)].concat());
    media.dispatch(fd);
    let (tag, _) = pulse.request(30);
    pulse.send(2, tag, &[]);
    assert_eq!(media.dispatch(fd), [Change::Audio]);
    assert!(media.audio().streams.is_empty());
}
