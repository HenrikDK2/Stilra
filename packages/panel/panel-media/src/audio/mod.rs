mod link;
mod snapshot;
mod wire;
pub(crate) use link::Link;
pub use snapshot::{Audio, Endpoint};
use std::{
    collections::HashMap,
    env, fs, io,
    os::fd::{AsFd, BorrowedFd},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
};

use stilra_os::xdg;

use wire::{
    Fields, TAG_FALSE, TAG_NULL, TAG_PROPLIST, TAG_TRUE, Wire, blob, invalid, number, string,
};

// Pulse native v13 includes stream application properties and needs no shared memory.
const VERSION: u32 = 13;
const VERSION_MASK: u32 = 0xffff;
const COOKIE_LEN: usize = 256;

/// Pulse command ids. `REPLY` answers a pending request; the rest are requests.
const REPLY: u32 = 2;
const AUTH: u32 = 8;
const SET_CLIENT_NAME: u32 = 9;
const SET_SINK_VOLUME: u32 = 36;
const SET_STREAM_VOLUME: u32 = 37;
const SET_SINK_MUTE: u32 = 39;
const SET_STREAM_MUTE: u32 = 40;
const SET_DEFAULT_SINK: u32 = 44;
const SUBSCRIBE_EVENT: u32 = 66;
const SERVER: u32 = 20;
const OUTPUTS: u32 = 22;
const STREAMS: u32 = 30;
const SUBSCRIBE: u32 = 35;

/// Subscription event facilities (low bits of the event number).
const FACILITY_MASK: u32 = 15;
const FACILITY_SINK: u32 = 0;
const FACILITY_SINK_INPUT: u32 = 2;
const FACILITY_SERVER: u32 = 7;

/// Subscription mask bits: sinks, sink inputs, server.
const SUBSCRIBE_MASK: u32 = 1 | 4 | 128;

/// Bits of `Client::initialized`, one per initial query answered.
const INIT_SERVER: u8 = 1;
const INIT_OUTPUTS: u8 = 2;
const INIT_STREAMS: u8 = 4;
const INIT_ALL: u8 = INIT_SERVER | INIT_OUTPUTS | INIT_STREAMS;

/// Pulse property key holding a client application name.
pub(super) const APPLICATION_NAME_KEY: &str = "application.name";
pub(super) const APPLICATION_ICON_KEY: &str = "application.icon_name";
pub(super) const APPLICATION_BINARY_KEY: &str = "application.process.binary";
const CLIENT_NAME: &[u8] = b"panel\0";

pub enum AudioCommand<'a> {
    Default(&'a str),
    Mute(bool),
    /// Set all channels to the given Pulse volume.
    Volume(u32),
    StreamVolume {
        index: u32,
        volume: u32,
    },
    StreamMute {
        index: u32,
        mute: bool,
    },
}

/// Pulse connection. `pending` maps request tags to the command awaiting a reply.
pub(crate) struct Client {
    wire: Wire,
    pending: HashMap<u32, u32>,
    /// `INIT_*` bits seen so far; the snapshot is available once all are set.
    initialized: u8,
    pub snapshot: Audio,
}

pub(crate) fn path() -> Option<PathBuf> {
    if let Ok(server) = env::var("PULSE_SERVER") {
        return Some(PathBuf::from(
            server.strip_prefix("unix:").unwrap_or(&server),
        ));
    }

    Some(xdg::runtime_dir()?.join("pulse/native"))
}

/// Reads the auth cookie, falling back to an all-zero cookie.
fn load_cookie() -> Vec<u8> {
    let explicit_path = env::var_os("PULSE_COOKIE").map(PathBuf::from);

    let config_path = || xdg::config_home().map(|config| config.join("pulse/cookie"));

    explicit_path
        .or_else(config_path)
        .and_then(|path| fs::read(path).ok())
        .filter(|cookie| cookie.len() == COOKIE_LEN)
        .unwrap_or_else(|| vec![0; COOKIE_LEN])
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
        blob(&mut args, &load_cookie());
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

    /// Reads ready packets. Returns whether the snapshot changed.
    pub fn dispatch(&mut self) -> io::Result<bool> {
        let mut changed = false;

        for packet in self.wire.packets()? {
            let mut fields = Fields(&packet);
            let cmd = fields.num()?;
            let tag = fields.num()?;

            if cmd == SUBSCRIBE_EVENT {
                self.handle_subscribe_event(&mut fields)?;
                continue;
            }

            let Some(request) = self.pending.remove(&tag) else {
                continue;
            };

            if cmd != REPLY {
                return Err(invalid());
            }

            changed |= self.handle_reply(request, &mut fields)?;
        }

        self.snapshot.available = self.initialized == INIT_ALL;

        Ok(changed)
    }

    /// Re-queries the list that the event names.
    fn handle_subscribe_event(&mut self, fields: &mut Fields) -> io::Result<()> {
        let facility = fields.num()? & FACILITY_MASK;
        // Object index.
        fields.num()?;

        let list = match facility {
            FACILITY_SINK => OUTPUTS,
            FACILITY_SINK_INPUT => STREAMS,
            FACILITY_SERVER => SERVER,
            _ => return Ok(()),
        };

        self.request(list, &[])
    }

    /// Applies one reply. Returns whether the snapshot changed.
    fn handle_reply(&mut self, request: u32, fields: &mut Fields) -> io::Result<bool> {
        match request {
            AUTH => {
                if fields.num()? & VERSION_MASK < VERSION {
                    return Err(invalid());
                }

                self.send_client_name()?;

                Ok(false)
            }
            SET_CLIENT_NAME => {
                let mut mask = vec![];
                number(&mut mask, SUBSCRIBE_MASK);
                self.request(SUBSCRIBE, &mask)?;

                for query in [SERVER, OUTPUTS, STREAMS] {
                    self.request(query, &[])?;
                }

                Ok(false)
            }
            SERVER => {
                // Package name, version, user name and host name.
                for _ in 0..4 {
                    fields.text()?;
                }

                fields.fixed(wire::TAG_SAMPLE_SPEC, wire::SAMPLE_SPEC_LEN)?;
                self.snapshot.default_name = fields.text()?.map(str::to_owned);
                self.initialized |= INIT_SERVER;

                Ok(true)
            }
            OUTPUTS => {
                self.snapshot.outputs = snapshot::sinks(fields)?;
                self.initialized |= INIT_OUTPUTS;

                Ok(true)
            }
            STREAMS => {
                self.snapshot.streams = snapshot::sink_inputs(fields)?;
                self.initialized |= INIT_STREAMS;

                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn send_client_name(&mut self) -> io::Result<()> {
        let mut args = vec![TAG_PROPLIST];
        string(&mut args, APPLICATION_NAME_KEY);
        number(&mut args, CLIENT_NAME.len() as u32);
        blob(&mut args, CLIENT_NAME);
        args.push(TAG_NULL);

        self.request(SET_CLIENT_NAME, &args)
    }

    pub fn command(&mut self, cmd: AudioCommand) -> io::Result<()> {
        if !self.snapshot.available {
            return Err(io::ErrorKind::NotConnected.into());
        }

        let (command, args) = match cmd {
            AudioCommand::Default(name) => self.default_sink_request(name)?,
            AudioCommand::Mute(mute) => self.mute_request(mute)?,
            AudioCommand::Volume(volume) => self.sink_volume_request(volume)?,
            AudioCommand::StreamVolume { index, volume } => {
                self.stream_volume_request(index, volume)?
            }
            AudioCommand::StreamMute { index, mute } => self.stream_mute_request(index, mute)?,
        };

        self.wire.send(command, &args)?;

        Ok(())
    }

    fn default_sink_request(&self, name: &str) -> io::Result<(u32, Vec<u8>)> {
        if !self
            .snapshot
            .outputs
            .iter()
            .any(|output| output.name == name)
        {
            return Err(io::ErrorKind::NotFound.into());
        }

        let mut args = vec![];
        string(&mut args, name);

        Ok((SET_DEFAULT_SINK, args))
    }

    fn mute_request(&self, mute: bool) -> io::Result<(u32, Vec<u8>)> {
        let sink = self
            .snapshot
            .default_sink()
            .ok_or(io::ErrorKind::NotFound)?;

        let mut args = vec![];
        number(&mut args, sink.index);
        // Sink name is null: the index identifies the sink.
        args.push(TAG_NULL);
        args.push(if mute { TAG_TRUE } else { TAG_FALSE });

        Ok((SET_SINK_MUTE, args))
    }

    fn sink_volume_request(&self, volume: u32) -> io::Result<(u32, Vec<u8>)> {
        let sink = self
            .snapshot
            .default_sink()
            .ok_or(io::ErrorKind::NotFound)?;

        let mut args = vec![];
        number(&mut args, sink.index);
        // Sink name is null: the index identifies the sink.
        args.push(TAG_NULL);
        push_volume(&mut args, sink, volume);

        Ok((SET_SINK_VOLUME, args))
    }

    fn stream_volume_request(&self, index: u32, volume: u32) -> io::Result<(u32, Vec<u8>)> {
        let stream = self.stream(index)?;

        let mut args = vec![];
        number(&mut args, stream.index);
        push_volume(&mut args, stream, volume);

        Ok((SET_STREAM_VOLUME, args))
    }

    fn stream_mute_request(&self, index: u32, mute: bool) -> io::Result<(u32, Vec<u8>)> {
        self.stream(index)?;

        let mut args = vec![];
        number(&mut args, index);
        args.push(if mute { TAG_TRUE } else { TAG_FALSE });

        Ok((SET_STREAM_MUTE, args))
    }

    fn stream(&self, index: u32) -> io::Result<&Endpoint> {
        self.snapshot
            .streams
            .iter()
            .find(|stream| stream.index == index)
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }
}

/// Appends a volume tag with `volume` for every channel of `endpoint`.
fn push_volume(args: &mut Vec<u8>, endpoint: &Endpoint, volume: u32) {
    args.push(wire::TAG_VOLUME);
    args.push(endpoint.volume.len() as u8);

    for _ in &endpoint.volume {
        args.extend(volume.to_be_bytes());
    }
}
