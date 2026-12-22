//! The other end of a [`Client`], answered packet by packet.

use super::{
    AUTH, Client, INPUTS, OUTPUTS, REPLY, SERVER, SET_CLIENT_NAME, STREAMS, SUBSCRIBE_EVENT,
    VERSION, apps, restore,
    snapshot::Audio,
    source_mute,
    wire::{Fields, TAG_NULL, TAG_PROPLIST, Wire, blob, number, string},
};
use std::os::unix::net::UnixStream;

pub(super) struct TestServer {
    pub client: Client,
    wire: Wire,
}

pub(super) fn text(value: &str) -> Vec<u8> {
    let mut out = vec![];
    string(&mut out, value);
    out
}

fn property(out: &mut Vec<u8>, key: &str, value: &str) {
    let value = [value.as_bytes(), b"\0"].concat();
    string(out, key);
    number(out, value.len() as u32);
    blob(out, &value);
}

fn properties(values: &[(&str, &str)]) -> Vec<u8> {
    let mut out = vec![TAG_PROPLIST];
    for (key, value) in values {
        property(&mut out, key, value);
    }
    out.push(TAG_NULL);
    out
}

pub(super) fn client_entry(index: u32, name: &str) -> Vec<u8> {
    let mut out = vec![];
    number(&mut out, index);
    string(&mut out, name);
    number(&mut out, u32::MAX);
    string(&mut out, "driver");
    out.extend(properties(&[("application.name", name)]));
    out
}

pub(super) fn stream_entry(
    index: u32,
    name: &str,
    volume: &[u32],
    muted: bool,
    extra: &[(&str, &str)],
) -> Vec<u8> {
    let mut out = vec![];
    number(&mut out, index);
    string(&mut out, "Playback");
    for value in [u32::MAX, 3, 1] {
        number(&mut out, value);
    }
    out.extend(b"a\x03\x02\0\0\xbb\x80m\x02\x01\x02v");
    out.push(volume.len() as u8);
    out.extend(volume.iter().flat_map(|level| level.to_be_bytes()));
    out.extend([b"U\0\0\0\0\0\0\0\0".as_slice(); 2].concat());
    string(&mut out, "resampler");
    string(&mut out, "driver");
    out.push(if muted { b'1' } else { b'0' });
    out.extend(properties(
        &[[("application.name", name)].as_slice(), extra].concat(),
    ));
    out
}

impl TestServer {
    pub fn connected() -> Self {
        let (client, server) = UnixStream::pair().unwrap();
        let mut client = Client {
            wire: Wire::new(client).unwrap(),
            pending: Default::default(),
            source_mute: source_mute::Confirmation::default(),
            apps: apps::Watch::default(),
            initialized: 0,
            snapshot: Audio::default(),
        };
        client.request(AUTH, &[]).unwrap();

        Self {
            client,
            wire: Wire::new(server).unwrap(),
        }
    }

    pub fn ready(package: &str) -> Self {
        let mut server = Self::connected();
        server.handshake(package);
        server.requests();
        server
    }

    pub fn handshake(&mut self, package: &str) {
        let mut version = vec![];
        number(&mut version, VERSION);
        self.answer(AUTH, &version);
        self.answer(SET_CLIENT_NAME, &[]);
        let info = [
            text(package),
            text("17.0"),
            text("user"),
            text("host"),
            b"a\x03\x02\0\0\xbb\x80NN".to_vec(),
        ];
        self.answer(SERVER, &info.concat());
        for list in [OUTPUTS, STREAMS, INPUTS] {
            self.answer(list, &[]);
        }
        assert!(self.client.snapshot.available);
    }

    /// Requests since the last call, by command and arguments.
    pub fn requests(&mut self) -> Vec<(u32, Vec<u8>)> {
        let packets = match self.wire.packets() {
            Ok(packets) => packets,
            Err(error) => panic!("client hung up: {error}"),
        };
        packets
            .iter()
            .map(|packet| {
                let mut fields = Fields(packet);
                let command = fields.num().unwrap();
                fields.num().unwrap();
                (command, fields.0.to_vec())
            })
            .collect()
    }

    fn tag(&self, request: u32) -> u32 {
        let tags = self.client.pending.iter();
        tags.filter(|(_, pending)| **pending == request)
            .map(|(tag, _)| *tag)
            .max()
            .unwrap_or_else(|| panic!("request {request} is not pending"))
    }

    fn send(&mut self, command: u32, tag: u32, body: &[u8]) {
        // The client reads command and tag as two numbers; `Wire` numbers its own packets.
        self.wire.send_tagged(command, tag, body).unwrap();
        self.client.dispatch().unwrap();
    }

    pub fn answer(&mut self, request: u32, body: &[u8]) {
        self.send(REPLY, self.tag(request), body);
    }

    pub fn refuse(&mut self, request: u32) {
        let mut code = vec![];
        number(&mut code, 1);
        self.send(0, self.tag(request), &code);
    }

    pub fn event(&mut self, kind: u32, index: u32) {
        let mut body = vec![];
        number(&mut body, kind);
        number(&mut body, index);
        self.send(SUBSCRIBE_EVENT, u32::MAX, &body);
    }

    pub fn entry_event(&mut self) {
        self.send(restore::EXTENSION, u32::MAX, &[]);
    }
}
