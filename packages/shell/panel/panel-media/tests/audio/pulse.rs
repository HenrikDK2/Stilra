//! Scripted Pulse server: wire encoders and the initial query exchange.
use panel_media::{Change, Media};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

pub fn num(n: u32) -> Vec<u8> {
    [&b"L"[..], &n.to_be_bytes()].concat()
}

pub fn text(value: &str) -> Vec<u8> {
    [&b"t"[..], value.as_bytes(), &[0]].concat()
}

pub fn volume(n: u32) -> Vec<u8> {
    [&b"v\x02"[..], &n.to_be_bytes(), &n.to_be_bytes()].concat()
}

pub fn sample() -> Vec<u8> {
    [&b"a\x03\x02"[..], &48000u32.to_be_bytes()].concat()
}

pub fn property(key: &str, value: &str) -> Vec<u8> {
    let data = [value.as_bytes(), &[0]].concat();

    [
        text(key),
        num(data.len() as u32),
        vec![b'x'],
        (data.len() as u32).to_be_bytes().into(),
        data,
    ]
    .concat()
}

pub fn properties(app: &str, icon: &str) -> Vec<u8> {
    [
        vec![b'P'],
        property("application.name", app),
        property("application.icon_name", icon),
        property("media.role", "video"),
        vec![b'N'],
    ]
    .concat()
}

pub fn output(index: u32, name: &str, level: u32, muted: bool) -> Vec<u8> {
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

pub fn stream(index: u32, app: &str, icon: &str, level: u32, muted: bool) -> Vec<u8> {
    [
        num(index),
        text("video"),
        num(7),
        num(9),
        num(1),
        sample(),
        b"m\x02\x01\x02".to_vec(),
        volume(level),
        vec![b'U'],
        vec![0; 8],
        vec![b'U'],
        vec![0; 8],
        text("PipeWire"),
        text("PipeWire"),
        vec![if muted { b'1' } else { b'0' }],
        properties(app, icon),
    ]
    .concat()
}

pub fn server(name: &str) -> Vec<u8> {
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

pub struct Script(pub UnixStream);
impl Script {
    pub fn request(&mut self, expected: u32) -> (u32, Vec<u8>) {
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

    pub fn send(&mut self, cmd: u32, tag: u32, data: &[u8]) {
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
pub fn handshake(media: &mut Media, pulse: &mut Script, fd: i32, default: &str, outputs: &[u8]) {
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
    assert_eq!(mask, num(135));
    pulse.send(2, subscribe, &[]);
    let (info, _) = pulse.request(20);
    pulse.send(2, info, &server(default));
    let (sinks, _) = pulse.request(22);
    pulse.send(2, sinks, outputs);
    let (streams, _) = pulse.request(30);
    pulse.send(2, streams, &stream(3, "Browser", "firefox", 32768, false));
    let (sources, _) = pulse.request(24);
    pulse.send(2, sources, &[]);
    assert_eq!(media.dispatch(fd), [Change::Audio]);
}
