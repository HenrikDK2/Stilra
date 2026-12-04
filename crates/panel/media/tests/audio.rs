use panel_media::{AudioCommand, Change, Media};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Duration, Instant};

fn num(n: u32) -> Vec<u8> {
    [&b"L"[..], &n.to_be_bytes()].concat()
}

fn text(value: &str) -> Vec<u8> {
    [&b"t"[..], value.as_bytes(), &[0]].concat()
}

fn volume(n: u32) -> Vec<u8> {
    [&b"v\x02"[..], &n.to_be_bytes(), &n.to_be_bytes()].concat()
}

fn sample() -> Vec<u8> {
    [&b"a\x03\x02"[..], &48000u32.to_be_bytes()].concat()
}

fn properties() -> Vec<u8> {
    [
        vec![b'P'],
        text("application.name"),
        num(8),
        vec![b'x'],
        8u32.to_be_bytes().into(),
        b"Browser\0N".to_vec(),
    ]
    .concat()
}

fn output(index: u32, name: &str, level: u32, muted: bool) -> Vec<u8> {
    [
        num(index),
        text(name),
        text("Speakers"),
        sample(),
        b"m\x02\x01\x02".to_vec(),
        num(7),
        volume(level),
        vec![if muted { b'1' } else { b'0' }],
        num(8),
        text("monitor"),
        vec![b'U'],
        vec![0; 8],
        text("PipeWire"),
        num(0),
        b"PNU".to_vec(),
        vec![0; 8],
    ]
    .concat()
}

fn stream() -> Vec<u8> {
    [
        num(3),
        text("video"),
        num(7),
        num(9),
        num(1),
        sample(),
        b"m\x02\x01\x02".to_vec(),
        volume(32768),
        vec![b'U'],
        vec![0; 8],
        vec![b'U'],
        vec![0; 8],
        text("PipeWire"),
        text("PipeWire"),
        vec![b'0'],
        properties(),
    ]
    .concat()
}

fn server(name: &str) -> Vec<u8> {
    [
        text("PipeWire"),
        text("1"),
        text("user"),
        text("host"),
        sample(),
        text(name),
        vec![b'N'],
        num(335),
    ]
    .concat()
}

struct Script(UnixStream);
impl Script {
    fn request(&mut self, expected: u32) -> (u32, Vec<u8>) {
        let mut header = [0; 20];
        self.0.read_exact(&mut header).unwrap();
        assert_eq!(&header[4..8], &[255; 4]);
        let size = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
        let mut payload = vec![0; size];
        self.0.read_exact(&mut payload).unwrap();
        assert_eq!(payload[..5], num(expected));
        assert_eq!(payload[5], b'L');

        (
            u32::from_be_bytes(payload[6..10].try_into().unwrap()),
            payload.split_off(10),
        )
    }

    fn send(&mut self, cmd: u32, tag: u32, data: &[u8]) {
        let mut frame = vec![];
        frame.extend(((10 + data.len()) as u32).to_be_bytes());
        frame.extend([255; 4]);
        frame.extend([0; 12]);
        frame.extend(num(cmd));
        frame.extend(num(tag));
        frame.extend(data);
        self.0.write_all(&frame).unwrap();
    }
}

/// Runs the initial query exchange; the final dispatch publishes the snapshot.
fn handshake(media: &mut Media, pulse: &mut Script, fd: i32, default: &str, outputs: &[u8]) {
    let (auth, args) = pulse.request(8);
    assert_eq!(
        args[..10],
        [num(13), vec![b'x'], 256u32.to_be_bytes().into()].concat()
    );
    assert_eq!(args.len(), 266);
    pulse.send(2, auth, &num(35));
    media.dispatch(fd);
    let (name, args) = pulse.request(9);
    assert_eq!(args[0], b'P');
    pulse.send(2, name, &num(3));
    media.dispatch(fd);
    let (subscribe, mask) = pulse.request(35);
    assert_eq!(mask, num(133));
    pulse.send(2, subscribe, &[]);
    let (info, _) = pulse.request(20);
    pulse.send(2, info, &server(default));
    let (sinks, _) = pulse.request(22);
    pulse.send(2, sinks, outputs);
    let (streams, _) = pulse.request(30);
    pulse.send(2, streams, &stream());
    assert_eq!(media.dispatch(fd), [Change::Audio]);
}

#[test]
fn pulse_session() {
    let path = std::env::temp_dir().join(format!("panel-media-pulse-{}", std::process::id()));
    let listener = UnixListener::bind(&path).unwrap();
    let mut media = Media::connect(None, Some(&path));
    let fd = media.fds().next().unwrap().fd.as_raw_fd();
    let mut pulse = Script(listener.accept().unwrap().0);
    std::fs::remove_file(path).unwrap();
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

/// Server restarts: the widget hides on hangup and returns when the socket reappears.
/// The socket directory is missing at start, as when PipeWire starts after the panel.
#[test]
fn pulse_reconnect() {
    let name = format!("panel-media-reconnect-{}", std::process::id());
    let runtime = std::env::temp_dir().join(name);
    let socket = runtime.join("pulse/native");
    let _ = std::fs::remove_dir_all(&runtime);
    std::fs::create_dir_all(&runtime).unwrap();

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

    std::fs::remove_dir_all(&runtime).unwrap();
}
