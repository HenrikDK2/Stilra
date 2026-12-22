//! Levels the server keeps per application for its next stream (`module-stream-restore`).
//!
//! PulseAudio applies an entry before the first sample. PipeWire accepts the same writes, but
//! its session manager only honours the one for notification sounds, see `prime`.

use super::{
    Client,
    apps::{Identity, NAME_BYTES, Server},
    snapshot::scaled,
    wire::{Fields, TAG_CHANNEL_MAP, TAG_NULL, TAG_VOLUME, boolean, number, string},
};
use std::io;

pub(super) const EXTENSION: u32 = 87;
/// Local id of the extension's READ in `pending`; its other requests stay `EXTENSION`.
pub(super) const READ_ENTRIES: u32 = EXTENSION | 1 << 16;

const MODULE: &str = "module-stream-restore";
const READ: u32 = 1;
const WRITE: u32 = 2;
const FOLLOW: u32 = 4;
const REPLACE: u32 = 2;
/// The one position of a mono map, which the server spreads over every channel of a stream.
const MONO: &[u8] = &[0];
/// Most entries kept. PulseAudio itself drops entries unused for long.
const MAX_ENTRIES: usize = 1024;
const PLAYBACK: &str = "sink-input-by-";

/// What the server does with the level of an application without a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// It has no way to keep it: apply it to the first stream.
    No,
    /// It takes the level, but its settings can ignore it: check the first stream.
    Unsure,
    /// The first stream starts with it, or with what another mixer chose since.
    Yes,
}

/// Stored level of an application without a stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// `sink-input-by-application-name:Firefox`, or by media role, application ID, media name.
    pub name: String,
    /// Per channel as in [`crate::Endpoint::volume`]; empty when only the mute state is kept.
    pub volume: Vec<u32>,
    pub muted: bool,
    channels: Vec<u8>,
    /// Output the user chose for the app; a write has to carry it or it is lost.
    device: Option<String>,
}

/// Whether `name` is an entry for playback that this client can address.
pub(super) fn usable(name: &str) -> bool {
    name.len() <= NAME_BYTES && name.starts_with(PLAYBACK) && !name.contains(char::is_control)
}

/// The application, role or stream name inside an entry name.
///
/// ```
/// use stilra_pulse::entry_label;
/// assert_eq!(entry_label("sink-input-by-application-name:Firefox"), Some("Firefox"));
/// assert_eq!(entry_label("source-output-by-application-name:Firefox"), None);
/// ```
pub fn entry_label(name: &str) -> Option<&str> {
    let (_, label) = name.strip_prefix(PLAYBACK)?.split_once(':')?;

    (!label.is_empty()).then_some(label)
}

pub(super) fn entries(fields: &mut Fields) -> io::Result<Vec<Entry>> {
    let mut list = vec![];

    while !fields.0.is_empty() {
        let name = fields.text()?.unwrap_or_default();
        let channels = fields.channels()?;
        let volume = fields.stored_volume()?;
        let device = fields.text()?;
        let muted = fields.boolean()?;

        if list.len() < MAX_ENTRIES && usable(name) {
            list.push(Entry {
                name: name.to_owned(),
                volume,
                muted,
                channels: channels.to_vec(),
                device: device.map(str::to_owned),
            });
        }
    }

    Ok(list)
}

fn header(command: u32) -> Vec<u8> {
    let mut args = vec![];
    number(&mut args, u32::MAX);
    string(&mut args, MODULE);
    number(&mut args, command);
    args
}

fn write(name: &str, known: Option<&Entry>, volume: u32, muted: bool) -> Vec<u8> {
    let mut args = header(WRITE);
    number(&mut args, REPLACE);
    // Also for a stream that began while this request was on its way.
    boolean(&mut args, true);
    string(&mut args, name);

    let kept = known
        .filter(|entry| !entry.volume.is_empty() && entry.volume.len() == entry.channels.len());
    let (channels, volume) = match kept {
        Some(entry) => (entry.channels.as_slice(), scaled(&entry.volume, volume)),
        None => (MONO, vec![volume]),
    };
    args.push(TAG_CHANNEL_MAP);
    args.push(channels.len() as u8);
    args.extend(channels);
    args.push(TAG_VOLUME);
    args.push(volume.len() as u8);
    args.extend(volume.iter().flat_map(|level| level.to_be_bytes()));

    match known.and_then(|entry| entry.device.as_deref()) {
        Some(device) => string(&mut args, device),
        None => args.push(TAG_NULL),
    }
    boolean(&mut args, muted);

    args
}

impl Client {
    /// Sets the level an application without a stream starts its next one with. `app` has the
    /// names its streams carry, `volume` one level per channel or one for all.
    pub fn set_silent(&mut self, app: &Identity, volume: &[u32], muted: bool) -> io::Result<Kept> {
        if !self.snapshot.available {
            return Err(io::ErrorKind::NotConnected.into());
        }

        let Some(name) = app.entry.as_deref().filter(|name| usable(name)) else {
            return Ok(Kept::No);
        };

        match self.apps.server {
            Server::PipeWire => {
                let taken = self.prime(app, volume, muted)?;
                Ok(if taken { Kept::Unsure } else { Kept::No })
            }
            Server::Pulse if self.apps.no_entries => Ok(Kept::No),
            Server::Pulse => {
                // Unread, a write could drop the output chosen for the app.
                let Some(entries) = &self.snapshot.entries else {
                    return Ok(Kept::No);
                };
                let known = entries.iter().find(|entry| entry.name == name);
                let loudest = volume.iter().copied().max().unwrap_or(0);
                let args = write(name, known, loudest, muted);
                self.request(EXTENSION, &args)?;
                self.read_entries()?;
                Ok(Kept::Yes)
            }
        }
    }

    pub(super) fn read_entries(&mut self) -> io::Result<()> {
        // An older list must not undo a newer write.
        self.pending.retain(|_, query| *query != READ_ENTRIES);
        let tag = self.wire.send(EXTENSION, &header(READ))?;
        self.pending.insert(tag, READ_ENTRIES);

        Ok(())
    }

    pub(super) fn follow_entries(&mut self, on: bool) -> io::Result<()> {
        let mut args = header(FOLLOW);
        boolean(&mut args, on);

        self.request(EXTENSION, &args)
    }

    /// The server reports a changed entry without naming it.
    pub(super) fn entries_changed(&mut self) -> io::Result<()> {
        if self.apps.on() {
            self.read_entries()?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests;
