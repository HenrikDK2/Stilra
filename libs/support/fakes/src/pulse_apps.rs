//! Applications of the Pulse fake: connected clients, their streams and the levels that
//! `module-stream-restore` keeps for the next one.

use crate::pulse_answer::{Event, Outcome};
use crate::pulse_state::State;
use crate::pulse_wire::{event, number, properties, stream, string, volume_pair};
use std::collections::BTreeMap;

const READ: u32 = 1;
const WRITE: u32 = 2;
const SUBSCRIBE: u32 = 4;
const FIRST_INDEX: u32 = 100;

/// One application stream.
pub struct AppStream {
    pub index: u32,
    pub name: String,
    pub volume: u32,
    pub muted: bool,
}

#[derive(Default)]
pub struct Apps {
    pub clients: Vec<(u32, String)>,
    pub streams: Vec<AppStream>,
    /// Entry name to level and mute state.
    pub entries: BTreeMap<String, (u32, bool)>,
    /// The server runs without the extension.
    pub no_restore: bool,
    /// The server is PipeWire's, whose session manager keeps the levels.
    pub pipewire: bool,
    /// Subscription mask the client asked for last.
    pub mask: u32,
    next: u32,
}

fn client((index, name): &(u32, String)) -> Vec<u8> {
    [
        number(*index),
        string(name.as_bytes()),
        number(u32::MAX),
        string(b"driver"),
        properties(&[("application.name", name)]),
    ]
    .concat()
}

fn entry(name: &str) -> String {
    format!("sink-input-by-application-name:{name}")
}

impl Apps {
    fn index(&mut self) -> u32 {
        self.next += 1;

        FIRST_INDEX + self.next
    }

    pub fn connect(&mut self, name: &str) -> u32 {
        let index = self.index();
        self.clients.push((index, name.into()));

        index
    }

    /// A new stream starts with its entry, as in PulseAudio.
    pub fn start(&mut self, name: &str) -> u32 {
        let index = self.index();
        let kept = self.entries.get(&entry(name)).filter(|_| !self.no_restore);
        let (volume, muted) = kept.copied().unwrap_or((65_536, false));
        self.streams.push(AppStream {
            index,
            name: name.into(),
            volume,
            muted,
        });

        index
    }

    pub fn stream(&mut self, index: u32) -> Option<&mut AppStream> {
        self.streams.iter_mut().find(|stream| stream.index == index)
    }

    pub fn list_clients(&self) -> Vec<u8> {
        self.clients.iter().flat_map(client).collect()
    }

    /// One client, or nothing for one that left.
    pub fn describe_client(&self, index: u32) -> Option<Vec<u8>> {
        self.clients.iter().find(|(at, _)| *at == index).map(client)
    }

    pub fn list_streams(&self) -> Vec<u8> {
        let one = |app: &AppStream| {
            let names = [
                ("application.name", app.name.as_str()),
                ("module-stream-restore.id", &entry(&app.name)),
            ];
            stream(
                app.index,
                b"Playback",
                (app.volume, app.muted),
                &properties(&names),
            )
        };

        self.streams.iter().flat_map(one).collect()
    }

    fn list_entries(&self) -> Vec<u8> {
        let one = |(name, (volume, muted)): (&String, &(u32, bool))| {
            [
                string(name.as_bytes()),
                b"m\x02\x01\x02".to_vec(),
                volume_pair(*volume),
                b"N".to_vec(),
                vec![if *muted { b'1' } else { b'0' }],
            ]
            .concat()
        };

        self.entries.iter().flat_map(one).collect()
    }
}

/// The volume or mute state of an application stream.
pub fn change_stream(state: &mut State, index: u32, change: Result<u32, bool>) -> Outcome {
    let Some(stream) = state.apps.stream(index) else {
        return Err(format!("no stream {index}"));
    };

    let recorded = match change {
        Ok(volume) => {
            stream.volume = volume;
            Event::AppVolume(stream.name.clone(), volume)
        }
        Err(muted) => {
            stream.muted = muted;
            Event::AppMuted(stream.name.clone(), muted)
        }
    };

    Ok((vec![], vec![event(0x12, index)], Some(recorded)))
}

/// `module-stream-restore`. `None` answers with an error, as a server without it does.
pub fn extension(state: &mut State, body: &[u8]) -> Option<Outcome> {
    const HEADER: usize = 5 + "tmodule-stream-restore\0".len();

    if state.apps.no_restore {
        return None;
    }

    let number_at = |at: usize| {
        let bytes = body.get(at + 1..at + 5)?;
        Some(u32::from_be_bytes(bytes.try_into().ok()?))
    };

    Some(match number_at(HEADER) {
        Some(READ) => Ok((state.apps.list_entries(), vec![], None)),
        Some(SUBSCRIBE) => Ok((vec![], vec![], None)),
        Some(WRITE) => write(state, &body[HEADER + 5..]),
        command => Err(format!("stream restore command {command:?}")),
    })
}

/// Update mode, the flag for running streams, then one entry.
fn write(state: &mut State, body: &[u8]) -> Outcome {
    let invalid = || format!("stream restore write {body:?}");
    let rest = body.strip_prefix(b"L\0\0\0\x021t").ok_or_else(invalid)?;
    let end = rest
        .iter()
        .position(|byte| *byte == 0)
        .ok_or_else(invalid)?;
    let name = String::from_utf8_lossy(&rest[..end]).into_owned();
    let map = usize::from(*rest.get(end + 2).ok_or_else(invalid)?);
    // Tag and count of the volume follow the channel map.
    let first = end + 3 + map + 2;
    let level = rest.get(first..first + 4).ok_or_else(invalid)?;
    let volume = u32::from_be_bytes(level.try_into().expect("four bytes"));
    let muted = rest.ends_with(b"1");
    state.apps.entries.insert(name.clone(), (volume, muted));

    Ok((
        vec![],
        vec![],
        Some(Event::Entry {
            name,
            volume,
            muted,
        }),
    ))
}
