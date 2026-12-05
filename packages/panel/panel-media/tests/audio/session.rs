use super::pulse::*;
use panel_media::{AudioCommand, Change, Media};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixListener;
use std::time::{Duration, Instant};
use stilra_test::Sandbox;

#[test]
fn pulse_session() {
    let sandbox = Sandbox::new("panel-media-pulse");
    let path = sandbox.join("native");
    let listener = UnixListener::bind(&path).unwrap();
    let mut media = Media::connect(None, Some(&path));
    let fd = media.fds().next().unwrap().fd.as_raw_fd();
    let mut pulse = Script(listener.accept().unwrap().0);
    std::fs::remove_file(&path).unwrap();
    pulse
        .0
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    handshake(
        &mut media,
        &mut pulse,
        fd,
        "analog",
        &[
            output(1, "analog", 65536, false),
            output(2, "hdmi", 3000, true),
        ]
        .concat(),
    );
    assert!(media.audio().available);
    assert_eq!(media.audio().default_sink().unwrap().index, 1);
    assert_eq!(media.audio().outputs.len(), 2);
    assert_eq!(media.audio().streams[0].label, "Browser");
    assert_eq!(media.audio().streams[0].icon.as_deref(), Some("firefox"));

    for (command, code, data) in [
        (
            AudioCommand::Volume(45000),
            36,
            [num(1), vec![b'N'], volume(45000)].concat(),
        ),
        (
            AudioCommand::Mute(true),
            39,
            [num(1), b"N1".to_vec()].concat(),
        ),
        (AudioCommand::Default("hdmi"), 44, text("hdmi")),
        (
            AudioCommand::StreamVolume {
                index: 3,
                volume: 17000,
            },
            37,
            [num(3), volume(17000)].concat(),
        ),
    ] {
        media.audio_command(command).unwrap();
        let (tag, args) = pulse.request(code);
        assert_eq!(args, data);
        pulse.send(2, tag, &[]);
    }
    pulse.send(66, u32::MAX, &[num(0x17), num(0)].concat());
    media.dispatch(fd);
    let (info, _) = pulse.request(20);
    pulse.send(2, info, &server("hdmi"));
    media.dispatch(fd);
    assert!(media.audio().default_sink().unwrap().muted);
    assert!(media.fds().all(|i| !i.writable_interest));

    let start = Instant::now();

    for _ in 0..100 {
        pulse.send(66, u32::MAX, &[num(0x10), num(2)].concat());
        media.dispatch(fd);
        let (tag, _) = pulse.request(22);
        pulse.send(2, tag, &output(2, "hdmi", 17000, false));
        assert_eq!(media.dispatch(fd), [Change::Audio]);
    }

    eprintln!(
        "Pulse output change, scripted socket round trip: {:.2} us/event",
        start.elapsed().as_secs_f64() * 10_000.0
    );
    assert_eq!(media.audio().default_sink().unwrap().volume, [17000, 17000]);
    drop(pulse);
    assert_eq!(media.dispatch(fd), [Change::Audio]);
    assert!(!media.audio().available);
    assert_eq!(
        media.fds().count(),
        1,
        "only the reconnect watch stays armed"
    );
}
