mod snapshot;
mod wire;
pub use snapshot::{Audio, Endpoint};
use std::{
    collections::HashMap,
    env, fs, io,
    os::fd::{AsFd, BorrowedFd},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
};

use wire::{Fields, Wire, blob, invalid, number, string};

// Pulse native v13 includes stream application properties and needs no shared memory.
const VERSION: u32 = 13;
const REPLY: u32 = 2;
const AUTH: u32 = 8;
const SET_CLIENT_NAME: u32 = 9;
const SET_SINK_VOLUME: u32 = 36;
const SET_STREAM_VOLUME: u32 = 37;
const SET_SINK_MUTE: u32 = 39;
const SET_DEFAULT_SINK: u32 = 44;
const SUBSCRIBE_EVENT: u32 = 66;
const SERVER: u32 = 20;
const OUTPUTS: u32 = 22;
const STREAMS: u32 = 30;
const SUBSCRIBE: u32 = 35;

pub enum AudioCommand<'a> {
    Default(&'a str),
    Mute(bool),
    /// Set all channels to the given Pulse volume.
    Volume(u32),
    StreamVolume {
        index: u32,
        volume: u32,
    },
}

pub(crate) struct Client {
    wire: Wire,
    pending: HashMap<u32, u32>,
    initialized: u8,
    pub snapshot: Audio,
}

pub(crate) fn path() -> Option<PathBuf> {
    if let Ok(server) = env::var("PULSE_SERVER") {
        return Some(PathBuf::from(
            server.strip_prefix("unix:").unwrap_or(&server),
        ));
    }
    Some(PathBuf::from(env::var_os("XDG_RUNTIME_DIR")?).join("pulse/native"))
}

impl Client {
    pub fn connect(path: &Path) -> io::Result<Self> {
        let mut client = Self {
            wire: Wire::new(UnixStream::connect(path)?)?,
            pending: HashMap::new(),
            initialized: 0,
            snapshot: Audio::default(),
        };
        let mut args = vec![];
        number(&mut args, VERSION);
        let cookie = env::var_os("PULSE_COOKIE")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("XDG_CONFIG_HOME")
                    .map(PathBuf::from)
                    .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
                    .map(|p| p.join("pulse/cookie"))
            })
            .and_then(|p| fs::read(p).ok())
            .filter(|v| v.len() == 256)
            .unwrap_or_else(|| vec![0; 256]);
        blob(&mut args, &cookie);
        client.request(AUTH, &args)?;
        Ok(client)
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.wire.socket.as_fd()
    }

    pub fn wants_write(&self) -> bool {
        self.wire.wants_write()
    }

    fn request(&mut self, cmd: u32, args: &[u8]) -> io::Result<()> {
        let tag = self.wire.send(cmd, args)?;
        self.pending.insert(tag, cmd);
        Ok(())
    }

    pub fn dispatch(&mut self) -> io::Result<bool> {
        let mut changed = false;
        for packet in self.wire.packets()? {
            let mut fields = Fields(&packet);
            let cmd = fields.num()?;
            let tag = fields.num()?;
            if cmd == SUBSCRIBE_EVENT {
                let facility = fields.num()? & 15;
                fields.num()?;
                let list = match facility {
                    0 => OUTPUTS,
                    2 => STREAMS,
                    7 => SERVER,
                    _ => continue,
                };
                self.request(list, &[])?;
                continue;
            }
            let Some(request) = self.pending.remove(&tag) else {
                continue;
            };
            if cmd != REPLY {
                return Err(invalid());
            }
            match request {
                AUTH => {
                    if fields.num()? & 0xffff < VERSION {
                        return Err(invalid());
                    }
                    let mut args = vec![b'P'];
                    string(&mut args, "application.name");
                    number(&mut args, 6);
                    blob(&mut args, b"panel\0");
                    args.push(b'N');
                    self.request(SET_CLIENT_NAME, &args)?;
                }
                SET_CLIENT_NAME => {
                    let mut mask = vec![];
                    number(&mut mask, 1 | 4 | 128);
                    self.request(SUBSCRIBE, &mask)?;
                    for query in [SERVER, OUTPUTS, STREAMS] {
                        self.request(query, &[])?
                    }
                }
                SERVER => {
                    for _ in 0..4 {
                        fields.text()?;
                    }
                    fields.fixed(b'a', 6)?;
                    self.snapshot.default_name = fields.text()?.map(str::to_owned);
                    self.initialized |= 1;
                    changed = true;
                }
                OUTPUTS | STREAMS => {
                    let list = snapshot::endpoints(&mut fields, request == STREAMS)?;
                    if request == OUTPUTS {
                        self.snapshot.outputs = list;
                        self.initialized |= 2
                    } else {
                        self.snapshot.streams = list;
                        self.initialized |= 4
                    }
                    changed = true;
                }
                _ => {}
            }
        }
        self.snapshot.available = self.initialized == 7;
        Ok(changed)
    }

    pub fn command(&mut self, cmd: AudioCommand) -> io::Result<()> {
        if !self.snapshot.available {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let mut args = vec![];
        let command = match cmd {
            AudioCommand::Default(name) => {
                if !self.snapshot.outputs.iter().any(|e| e.name == name) {
                    return Err(io::ErrorKind::NotFound.into());
                }
                string(&mut args, name);
                SET_DEFAULT_SINK
            }
            AudioCommand::Mute(mute) => {
                let sink = self
                    .snapshot
                    .default_sink()
                    .ok_or(io::ErrorKind::NotFound)?;
                number(&mut args, sink.index);
                args.push(b'N');
                args.push(if mute { b'1' } else { b'0' });
                SET_SINK_MUTE
            }
            AudioCommand::Volume(volume) | AudioCommand::StreamVolume { volume, .. } => {
                let (endpoint, command) = match cmd {
                    AudioCommand::StreamVolume { index, .. } => (
                        self.snapshot.streams.iter().find(|e| e.index == index),
                        SET_STREAM_VOLUME,
                    ),
                    _ => (self.snapshot.default_sink(), SET_SINK_VOLUME),
                };
                let endpoint = endpoint.ok_or(io::ErrorKind::NotFound)?;
                number(&mut args, endpoint.index);
                if command == SET_SINK_VOLUME {
                    args.push(b'N')
                }
                args.push(b'v');
                args.push(endpoint.volume.len() as u8);
                for _ in &endpoint.volume {
                    args.extend(volume.to_be_bytes())
                }
                command
            }
        };
        self.wire.send(command, &args)?;
        Ok(())
    }
}
