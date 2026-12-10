//! A private PipeWire-Pulse endpoint for headless rail measurements
//! (port of scripts/fixtures/panel_audio_fixture.py).

use crate::common::Result;
use std::io::{BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;

const REPLY: u32 = 2;
const AUTH: u32 = 8;
const CLIENT_NAME: u32 = 9;
const SERVER_INFO: u32 = 20;
const SINKS: u32 = 22;
const SOURCES: u32 = 24;
const STREAMS: u32 = 30;
const SUBSCRIBE: u32 = 35;
const SUBSCRIPTION_EVENT: u32 = 66;
const NO_TAG: u32 = u32::MAX;

fn number(value: u32) -> Vec<u8> {
    let mut out = vec![b'L'];
    out.extend(value.to_be_bytes());

    out
}

fn string(value: &[u8]) -> Vec<u8> {
    let mut out = vec![b't'];
    out.extend(value);
    out.push(0);

    out
}

fn sample_spec() -> Vec<u8> {
    let mut out = vec![b'a', 3, 2];
    out.extend(48000u32.to_be_bytes());

    out
}

fn sink(volume: u32, muted: bool) -> Vec<u8> {
    let mut channels = vec![b'v', 2];
    channels.extend(volume.to_be_bytes());
    channels.extend(volume.to_be_bytes());
    let mut latency = vec![b'U'];
    latency.extend([0; 8]);

    [
        number(1),
        string(b"analog"),
        string(b"Speakers"),
        sample_spec(),
        vec![b'm', 2, 1, 2],
        number(7),
        channels,
        vec![if muted { b'1' } else { b'0' }],
        number(8),
        string(b"monitor"),
        latency.clone(),
        string(b"PipeWire"),
        number(0),
        b"PN".to_vec(),
        latency,
    ]
    .concat()
}

/// The listening socket; created before the panel starts so it can connect.
pub fn endpoint(directory: &Path) -> Result<UnixListener> {
    let path = directory.join("pulse");

    UnixListener::bind(&path).map_err(|e| format!("{}: {e}", path.display()))
}

/// One accepted panel connection.
pub struct Pulse {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Pulse {
    /// Accept the panel and answer its first queries (no streams and no sources).
    pub fn connected(listener: &UnixListener) -> Result<Pulse> {
        let (stream, _) = listener.accept().map_err(|e| e.to_string())?;
        let writer = stream.try_clone().map_err(|e| e.to_string())?;
        let mut peer = Pulse {
            reader: BufReader::new(stream),
            writer,
        };

        peer.answer(AUTH, number(35))?;
        peer.answer(CLIENT_NAME, number(3))?;
        peer.answer(SUBSCRIBE, Vec::new())?;
        peer.answer(SERVER_INFO, server_info())?;
        peer.answer(SINKS, sink(65536, false))?;
        peer.answer(STREAMS, Vec::new())?;
        peer.answer(SOURCES, Vec::new())?;

        Ok(peer)
    }

    /// Read one request of `command` and return its tag.
    fn request(&mut self, command: u32) -> Result<u32> {
        let mut header = [0u8; 20];
        self.reader
            .read_exact(&mut header)
            .map_err(|e| e.to_string())?;
        let size = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        let mut body = vec![0u8; size];
        self.reader
            .read_exact(&mut body)
            .map_err(|e| e.to_string())?;
        let mut prefix = number(command);
        prefix.push(b'L');

        if !body.starts_with(&prefix) || body.len() < 10 {
            return Err(format!(
                "pulse: unexpected request, wanted command {command}"
            ));
        }

        Ok(u32::from_be_bytes([body[6], body[7], body[8], body[9]]))
    }

    fn send(&mut self, command: u32, tag: u32, body: &[u8]) -> Result<()> {
        let payload = [number(command), number(tag), body.to_vec()].concat();
        let mut message = (payload.len() as u32).to_be_bytes().to_vec();
        message.extend(NO_TAG.to_be_bytes());
        message.extend([0; 12]);
        message.extend(payload);

        self.writer
            .write_all(&message)
            .and_then(|()| self.writer.flush())
            .map_err(|e| e.to_string())
    }

    fn answer(&mut self, command: u32, body: Vec<u8>) -> Result<()> {
        let tag = self.request(command)?;

        self.send(REPLY, tag, &body)
    }

    /// Announce a sink change and answer the panel's re-query with `volume`.
    pub fn update(&mut self, volume: u32) -> Result<()> {
        let event = [number(0x10), number(1)].concat();
        self.send(SUBSCRIPTION_EVENT, NO_TAG, &event)?;

        self.answer(SINKS, sink(volume, false))
    }
}

fn server_info() -> Vec<u8> {
    let mut out: Vec<u8> = [&b"PipeWire"[..], b"1", b"user", b"host"]
        .iter()
        .flat_map(|value| string(value))
        .collect();
    out.extend(sample_spec());
    out.extend(string(b"analog"));
    out.push(b'N');
    out.extend(number(335));

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_tagged_big_endian() {
        assert_eq!(number(0x0102), [b'L', 0, 0, 1, 2]);
    }

    #[test]
    fn server_info_carries_the_defaults() {
        let info = server_info();

        assert!(info.windows(7).any(|chunk| chunk == b"analog\0"));
        assert!(info.ends_with(&number(335)));
    }
}
