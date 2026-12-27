//! PulseAudio native protocol client for sinks, sources and playback streams.
#![forbid(unsafe_code)]

mod apps;
mod command;
pub mod cue;
mod link;
mod restore;
mod session;
mod snapshot;
mod source_mute;
#[cfg(test)]
mod test_server;
mod wire;
pub use apps::{AppClient, Identity, app_entry};
pub use link::{AudioEvent, LazyClient, Link};
pub use restore::{Entry, Kept, entry_label};
pub use session::{Session, SessionEvent, socket_path};
pub use snapshot::{Audio, Endpoint, scaled, spread, volume_percent, volume_raw};
use std::{
    collections::HashMap,
    env, fs, io,
    os::fd::{AsFd, BorrowedFd},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
};

use stilra_os_api::xdg;

use wire::{Fields, TAG_NULL, TAG_PROPLIST, Wire, blob, invalid, number, string};

// Pulse native v13 includes stream application properties and needs no shared memory.
const VERSION: u32 = 13;
const VERSION_MASK: u32 = 0xffff;
const COOKIE_LEN: usize = 256;

/// Pulse command ids. `REPLY` answers a pending request; the rest are requests.
const REPLY: u32 = 2;
const AUTH: u32 = 8;
const SET_CLIENT_NAME: u32 = 9;
const SUBSCRIBE_EVENT: u32 = 66;
const SERVER: u32 = 20;
const OUTPUTS: u32 = 22;
const INPUTS: u32 = 24;
const STREAMS: u32 = 30;
const SUBSCRIBE: u32 = 35;

/// Subscription event facilities (low bits of the event number).
const FACILITY_MASK: u32 = 15;
const FACILITY_SINK: u32 = 0;
const FACILITY_SOURCE: u32 = 1;
const FACILITY_SINK_INPUT: u32 = 2;
const FACILITY_CLIENT: u32 = 5;
const FACILITY_SERVER: u32 = 7;

/// Subscription mask bits: sinks, sink inputs, server.
const SUBSCRIBE_MASK: u32 = 1 | 2 | 4 | 128;

/// Bits of `Client::initialized`, one per initial query answered.
const INIT_SERVER: u8 = 1;
const INIT_OUTPUTS: u8 = 2;
const INIT_STREAMS: u8 = 4;
const INIT_INPUTS: u8 = 8;
const INIT_ALL: u8 = INIT_SERVER | INIT_OUTPUTS | INIT_STREAMS | INIT_INPUTS;

/// Pulse property key holding a client application name.
const APPLICATION_NAME_KEY: &str = "application.name";
const APPLICATION_ICON_KEY: &str = "application.icon_name";
const APPLICATION_BINARY_KEY: &str = "application.process.binary";
const APPLICATION_ID_KEY: &str = "application.id";
const APPLICATION_PID_KEY: &str = "application.process.id";
const MEDIA_ROLE_KEY: &str = "media.role";
/// Marks the desktop's own sounds, see [`cue::mark_own_sound`].
const OWN_SOUND_KEY: &str = "stilra.own-sound";
/// Name under which the server keeps a stream's volume; both servers put it on the stream.
const RESTORE_KEY: &str = "module-stream-restore.id";
const CLIENT_NAME: &[u8] = b"panel\0";

pub enum AudioCommand<'a> {
    DefaultSource(&'a str),
    SourceVolume {
        index: u32,
        volume: u32,
    },
    SourceMute {
        index: u32,
        mute: bool,
    },
    Default(&'a str),
    Mute(bool),
    /// Set all channels to the given Pulse volume.
    Volume(u32),
    /// Loudest channel of a stream; the others follow in proportion.
    StreamVolume {
        index: u32,
        volume: u32,
    },
    /// Every channel of a stream as given, see [`spread`].
    StreamLevel {
        index: u32,
        volume: &'a [u32],
    },
    StreamMute {
        index: u32,
        mute: bool,
    },
}

/// Pulse connection. `pending` maps request tags to the command awaiting a reply.
pub struct Client {
    wire: Wire,
    pending: HashMap<u32, u32>,
    source_mute: source_mute::Confirmation,
    apps: apps::Watch,
    /// `INIT_*` bits seen so far; the snapshot is available once all are set.
    initialized: u8,
    pub snapshot: Audio,
}

pub fn path() -> Option<PathBuf> {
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
            source_mute: source_mute::Confirmation::default(),
            apps: apps::Watch::default(),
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
        // An older list must not undo newer volume keys or a device change.
        if matches!(cmd, OUTPUTS | INPUTS) && self.snapshot.available {
            self.pending.retain(|_, query| *query != cmd);
        }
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
                changed |= self.handle_subscribe_event(&mut fields)?;
                continue;
            }

            if let Some(result) = self.source_mute_reply(cmd, tag, &mut fields) {
                changed |= result?;
                continue;
            }

            if cmd == restore::EXTENSION {
                self.entries_changed()?;
                continue;
            }

            let Some(request) = self.pending.remove(&tag) else {
                continue;
            };

            // Optional queries: a server may lack the extension or refuse the stream.
            if apps::optional(request) {
                changed |= self.optional_reply(request, (cmd == REPLY).then_some(&mut fields))?;
                continue;
            }

            if cmd != REPLY {
                return Err(invalid());
            }

            changed |= self.handle_reply(request, &mut fields)?;
        }

        self.snapshot.available = self.initialized == INIT_ALL;

        Ok(changed)
    }

    /// Re-queries the list that the event names. True when the snapshot changed already.
    fn handle_subscribe_event(&mut self, fields: &mut Fields) -> io::Result<bool> {
        let event = fields.num()?;
        let index = fields.num()?;
        let facility = event & FACILITY_MASK;

        let list = match facility {
            FACILITY_SINK => OUTPUTS,
            FACILITY_SOURCE => INPUTS,
            FACILITY_SINK_INPUT => STREAMS,
            FACILITY_CLIENT if self.apps.on() => return self.client_event(event, index),
            FACILITY_SERVER => SERVER,
            _ => return Ok(false),
        };

        self.request(list, &[]).map(|()| false)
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
                self.subscribe()?;

                for query in [SERVER, OUTPUTS, STREAMS, INPUTS] {
                    self.request(query, &[])?;
                }

                self.query_apps()?;

                Ok(false)
            }
            SERVER => {
                self.apps.server = apps::Server::named(fields.text()?.unwrap_or_default());
                self.snapshot.session_managed = self.apps.server == apps::Server::PipeWire;
                // Version, user name and host name.
                for _ in 0..3 {
                    fields.text()?;
                }

                fields.fixed(wire::TAG_SAMPLE_SPEC, wire::SAMPLE_SPEC_LEN)?;
                self.snapshot.default_name = fields.text()?.map(str::to_owned);
                self.snapshot.default_input_name = fields.text()?.map(str::to_owned);
                self.initialized |= INIT_SERVER;

                Ok(true)
            }
            OUTPUTS => {
                self.snapshot.outputs = snapshot::devices(fields, false)?;
                self.initialized |= INIT_OUTPUTS;

                Ok(true)
            }
            INPUTS => {
                self.snapshot.inputs = snapshot::devices(fields, true)?;
                self.initialized |= INIT_INPUTS;

                Ok(true)
            }
            STREAMS => {
                let mut streams = snapshot::sink_inputs(fields)?;
                if self.apps.server == apps::Server::PipeWire {
                    snapshot::mark_unsettled(&mut streams, &self.snapshot.streams);
                    for stream in &mut streams {
                        stream.app.stored_by_session();
                    }
                }
                self.snapshot.streams = streams;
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
}
