//! Stores the level of a silent application on PipeWire.
//!
//! The session manager keeps the volume that streams of an application last had and gives it to
//! the next one. It offers no way to write that, so the panel opens a paused stream without
//! sound that carries the application's name, sets the level on it and reads it back. The
//! stream stays while the user may still move the slider and closes with the list.

use super::{
    APPLICATION_ID_KEY, APPLICATION_NAME_KEY, Client, Identity, STREAMS,
    command::{SET_STREAM_MUTE, SET_STREAM_VOLUME},
    wire::{
        Fields, TAG_CHANNEL_MAP, TAG_NULL, TAG_PROPLIST, TAG_SAMPLE_SPEC, TAG_VOLUME, boolean,
        number, property,
    },
};
use std::{collections::VecDeque, io};

pub(super) const CREATE_STREAM: u32 = 3;
const DELETE_STREAM: u32 = 4;
/// Local id in `pending` of the last write to a carrier.
pub(super) const CARRIER_WRITTEN: u32 = SET_STREAM_MUTE | 1 << 16;
/// Marks a carrier, also for the panel of another session on this server.
pub(super) const CARRIER_KEY: &str = "stilra.volume-carrier";

/// The session manager hands the first of these to a stream with fewer channels, but leaves
/// the rest of a stream with more at zero. So the carrier has as many as 7.1 sound.
const CHANNELS: usize = 8;
/// Front left and right, rear left and right, front center, bass, side left and right.
const POSITIONS: [u8; CHANNELS] = [1, 2, 5, 6, 3, 7, 10, 11];
/// Signed 16-bit little endian at 48 kHz.
const SAMPLE_FORMAT: u8 = 3;
const RATE: u32 = 48_000;
/// Buffer bytes; nothing is ever written.
const BUFFER: u32 = 4096;
/// Writes the session manager may overrule with the level it restores.
const MAX_ATTEMPTS: u8 = 8;
/// Applications waiting for the carrier; more than one takes two clicks within a round trip.
const MAX_WAITING: usize = 16;

#[derive(Clone, PartialEq, Eq)]
struct Level {
    app: Identity,
    volume: [u32; CHANNELS],
    muted: bool,
}

#[derive(Clone, Copy)]
enum Stage {
    Creating,
    /// The level is on its way: stream channel, sink input index and attempts left.
    Writing(u32, u32, u8),
    /// The server took it. The next list shows whether it still holds.
    Setting(u32, u32, u8),
    /// The server reported the chosen level.
    Set(u32, u32),
    /// A twin with the same name and level is on its way. The session manager reads changes a
    /// moment after the server and drops those of a stream that is gone. The server answers
    /// the twin once the session manager linked it, so by then it is past this carrier.
    Closing(u32, u32),
    /// The twin was answered. The level is read once more: the session manager gives a new
    /// stream its old level, which can land after the first reading.
    Verifying(u32, u32),
}

impl Stage {
    fn channel(self) -> Option<u32> {
        match self {
            Self::Creating => None,
            Self::Writing(channel, ..)
            | Self::Setting(channel, ..)
            | Self::Set(channel, _)
            | Self::Closing(channel, _)
            | Self::Verifying(channel, _) => Some(channel),
        }
    }
}

#[derive(Default)]
pub(super) struct Prime {
    active: Option<(Level, Stage)>,
    waiting: VecDeque<Level>,
    closing: bool,
}

/// Level of a carrier as the server lists it.
pub(super) struct Carrier {
    pub index: u32,
    pub volume: Vec<u32>,
    pub muted: bool,
}

/// Session managers key by `application.id`, then `application.name`. Without either the
/// carrier would store the panel's own level.
fn addressable(app: &Identity) -> bool {
    app.id.is_some() || app.name.is_some()
}

/// The application's own channels, then its loudest level for those it may add.
fn spread(volume: &[u32]) -> [u32; CHANNELS] {
    let loudest = volume.iter().copied().max().unwrap_or(0);

    std::array::from_fn(|channel| volume.get(channel).copied().unwrap_or(loudest))
}

fn push_volume(args: &mut Vec<u8>, volume: &[u32; CHANNELS]) {
    args.push(TAG_VOLUME);
    args.push(CHANNELS as u8);
    args.extend(volume.iter().flat_map(|level| level.to_be_bytes()));
}

fn create(level: &Level) -> Vec<u8> {
    let mut args = vec![TAG_SAMPLE_SPEC, SAMPLE_FORMAT, CHANNELS as u8];
    args.extend(RATE.to_be_bytes());
    args.extend([TAG_CHANNEL_MAP, CHANNELS as u8]);
    args.extend(POSITIONS);
    // Default sink, by neither index nor name.
    number(&mut args, u32::MAX);
    args.push(TAG_NULL);
    number(&mut args, BUFFER);
    // Paused.
    boolean(&mut args, true);
    // Target length, prebuffer, request size and synchronization group.
    for value in [BUFFER, 0, BUFFER / 4, 0] {
        number(&mut args, value);
    }
    push_volume(&mut args, &level.volume);
    // Remap, remix, format, rate, channel, move and variable rate flags; muted; latency flag.
    for flag in [false; 7].into_iter().chain([level.muted, false]) {
        boolean(&mut args, flag);
    }

    args.push(TAG_PROPLIST);
    for (key, value) in [
        (APPLICATION_ID_KEY, level.app.id.as_deref()),
        (APPLICATION_NAME_KEY, level.app.name.as_deref()),
        (CARRIER_KEY, Some("1")),
    ] {
        if let Some(value) = value {
            property(&mut args, key, value);
        }
    }
    args.push(TAG_NULL);

    args
}

impl Client {
    /// Returns false for an application the session manager could not tell apart.
    pub(super) fn prime(
        &mut self,
        app: &Identity,
        volume: &[u32],
        muted: bool,
    ) -> io::Result<bool> {
        if !addressable(app) {
            return Ok(false);
        }

        let level = Level {
            app: app.clone(),
            volume: spread(volume),
            muted,
        };
        self.prime.closing = !self.apps.on();

        match &mut self.prime.active {
            Some((active, stage))
                if active.app == level.app && !matches!(stage, Stage::Closing(..)) =>
            {
                *active = level;
                if let Stage::Writing(channel, index, _)
                | Stage::Setting(channel, index, _)
                | Stage::Set(channel, index)
                | Stage::Verifying(channel, index) = *stage
                {
                    *stage = Stage::Writing(channel, index, MAX_ATTEMPTS);
                    self.write_carrier()?;
                }
            }
            Some((_, stage)) => {
                let set = matches!(stage, Stage::Set(..));
                self.prime
                    .waiting
                    .retain(|waiting| waiting.app != level.app);
                if self.prime.waiting.len() == MAX_WAITING {
                    return Ok(false);
                }
                self.prime.waiting.push_back(level);
                if set {
                    self.close_after_twin()?;
                }
            }
            None => self.open_carrier(level)?,
        }

        Ok(true)
    }

    fn open_carrier(&mut self, level: Level) -> io::Result<()> {
        self.request(CREATE_STREAM, &create(&level))?;
        self.prime.active = Some((level, Stage::Creating));

        Ok(())
    }

    fn delete_stream(&mut self, channel: u32) -> io::Result<()> {
        let mut args = vec![];
        number(&mut args, channel);

        self.wire.send(DELETE_STREAM, &args).map(drop)
    }

    fn close_after_twin(&mut self) -> io::Result<()> {
        if let Some((level, stage)) = &mut self.prime.active
            && let Stage::Set(channel, index) = *stage
        {
            *stage = Stage::Closing(channel, index);
            let twin = create(level);
            self.request(CREATE_STREAM, &twin)?;
        }

        Ok(())
    }

    /// Closes the carrier and opens the one that waits.
    fn next_carrier(&mut self) -> io::Result<()> {
        if let Some((_, stage)) = self.prime.active.take()
            && let Some(channel) = stage.channel()
        {
            self.delete_stream(channel)?;
        }

        match self.prime.waiting.pop_front() {
            Some(level) => self.open_carrier(level),
            None => Ok(()),
        }
    }

    /// The list closed: the carrier goes as soon as its level is kept.
    pub(super) fn close_carrier(&mut self) -> io::Result<()> {
        self.prime.closing = true;

        self.close_after_twin()
    }

    pub(super) fn prime_created(&mut self, fields: Option<&mut Fields>) -> io::Result<()> {
        let Some((_, stage)) = &mut self.prime.active else {
            return Ok(());
        };

        let Some(fields) = fields else {
            return self.next_carrier();
        };

        let (channel, index) = (fields.num()?, fields.num()?);
        if let Stage::Closing(carrier, at) = *stage {
            *stage = Stage::Verifying(carrier, at);
            self.delete_stream(channel)?;
            return self.request(STREAMS, &[]);
        }

        *stage = Stage::Writing(channel, index, MAX_ATTEMPTS);
        self.write_carrier()
    }

    fn write_carrier(&mut self) -> io::Result<()> {
        let Some((level, Stage::Writing(_, index, _))) = &self.prime.active else {
            return Ok(());
        };

        let mut args = vec![];
        number(&mut args, *index);
        push_volume(&mut args, &level.volume);
        let mut mute = vec![];
        number(&mut mute, *index);
        boolean(&mut mute, level.muted);

        self.wire.send(SET_STREAM_VOLUME, &args)?;
        let tag = self.wire.send(SET_STREAM_MUTE, &mute)?;
        // Only the latest write counts during a drag.
        self.pending.retain(|_, query| *query != CARRIER_WRITTEN);
        self.pending.insert(tag, CARRIER_WRITTEN);

        Ok(())
    }

    /// The server answers a write once it reached the session.
    pub(super) fn carrier_written(&mut self, taken: bool) -> io::Result<()> {
        let Some((_, stage)) = &mut self.prime.active else {
            return Ok(());
        };
        let Stage::Writing(channel, index, attempts) = *stage else {
            return Ok(());
        };

        if !taken {
            return self.next_carrier();
        }

        *stage = Stage::Setting(channel, index, attempts);
        self.request(STREAMS, &[])
    }

    /// Checks the carrier against each stream list the server sends.
    pub(super) fn carriers_listed(&mut self, carriers: &[Carrier]) -> io::Result<()> {
        let Some((level, stage)) = &mut self.prime.active else {
            return Ok(());
        };
        let (channel, index, attempts) = match *stage {
            Stage::Setting(channel, index, attempts) => (channel, index, attempts),
            Stage::Verifying(channel, index) => (channel, index, MAX_ATTEMPTS),
            _ => return Ok(()),
        };
        let Some(carrier) = carriers.iter().find(|carrier| carrier.index == index) else {
            return Ok(());
        };

        // The server keeps a cubic float, so a level reads back within a step.
        let set = carrier.muted == level.muted
            && carrier.volume.len() == CHANNELS
            && carrier
                .volume
                .iter()
                .zip(level.volume)
                .all(|(at, chosen)| at.abs_diff(chosen) <= 1);

        if set && matches!(stage, Stage::Verifying(..)) {
            return self.next_carrier();
        } else if set {
            *stage = Stage::Set(channel, index);
            if self.prime.closing || !self.prime.waiting.is_empty() {
                return self.close_after_twin();
            }
        } else if attempts == 0 {
            return self.next_carrier();
        } else {
            *stage = Stage::Writing(channel, index, attempts - 1);
            return self.write_carrier();
        }

        Ok(())
    }
}

/// Splits the panel's own carriers off a stream list.
pub(super) fn split(streams: Vec<super::Endpoint>) -> (Vec<super::Endpoint>, Vec<Carrier>) {
    let (carriers, streams): (Vec<_>, Vec<_>) =
        streams.into_iter().partition(|stream| stream.app.carrier);
    let carriers = carriers
        .into_iter()
        .map(|stream| Carrier {
            index: stream.index,
            volume: stream.volume,
            muted: stream.muted,
        })
        .collect();

    (streams, carriers)
}

#[cfg(test)]
mod tests;
