//! Levels of silent applications on PipeWire, read from and given to its session manager.
//!
//! WirePlumber keeps the level that streams of an application last had and hands it to the
//! next one as soon as that stream exists. Nothing asks for it directly, so the panel shows it
//! a stream that carries the application's name and never plays: without ports and with
//! automatic connection off it is linked to no output. An output that sleeps stays asleep, and
//! no other stream is affected.
//!
//! A new level is written to one such stream, then read back with a second one. That answer
//! comes from the store itself, so it also confirms the write.

mod link;
mod props;

use super::{APPLICATION_NAME_KEY, Identity, snapshot::spread};
use props::{CHANNELS, Level};
use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
    os::unix::net::UnixStream,
    path::Path,
};
use stilra_pipewire::protocol::{CLIENT_ID, ClientMessage, Encoder, Interface};

pub use stilra_pipewire::link::socket_path;

/// Most streams at once; more applications than that keep "unknown".
const MAX_STREAMS: usize = 128;
/// Readings of a write that may come too early.
const MAX_CHECKS: u8 = 8;

/// What the session manager said about an application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    /// Its next stream starts with this level.
    Level {
        app: Identity,
        volume: Vec<u32>,
        muted: bool,
    },
    /// It keeps the level written last.
    Stored { app: Identity },
}

enum Purpose {
    Read,
    /// `answered` once the session manager gave the stream its old level. Before that, a level
    /// written to it would be overruled.
    Write {
        level: Level,
        answered: bool,
        serial: u32,
    },
    /// Reads what the stream `writer` wrote.
    Check {
        writer: u32,
        left: u8,
    },
}

struct Stream {
    id: u32,
    app: Identity,
    purpose: Purpose,
}

/// One short connection to the PipeWire daemon.
pub struct Session {
    socket: UnixStream,
    encoder: Encoder,
    input: Vec<u8>,
    output: Vec<u8>,
    streams: Vec<Stream>,
    next: u32,
    events: Vec<SessionEvent>,
}

/// The session manager goes by ID, then by name. Without either it would use the panel's own.
fn addressable(app: &Identity) -> bool {
    app.id.is_some() || app.name.is_some()
}

impl Session {
    pub fn connect(path: &Path) -> io::Result<Self> {
        Self::over(UnixStream::connect(path)?)
    }

    fn over(socket: UnixStream) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        let mut session = Self {
            socket,
            encoder: Encoder::new(),
            input: vec![],
            output: vec![],
            streams: vec![],
            next: CLIENT_ID + 1,
            events: vec![],
        };
        session.send(&ClientMessage::Hello {
            version: Interface::Core.version(),
        })?;
        session.send(&ClientMessage::UpdateProperties {
            props: &[(APPLICATION_NAME_KEY, "panel")],
        })?;
        session.flush()?;

        Ok(session)
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }

    pub fn wants_write(&self) -> bool {
        !self.output.is_empty()
    }

    /// Nothing is on its way, so the connection can close.
    pub fn idle(&self) -> bool {
        self.streams.is_empty()
    }

    /// Asks for the level the next stream of `app` starts with. False when it cannot be told
    /// apart from others.
    pub fn read(&mut self, app: &Identity) -> io::Result<bool> {
        if !addressable(app) || self.streams.len() >= MAX_STREAMS {
            return Ok(false);
        }

        self.open(app.clone(), Purpose::Read)?;
        self.flush()?;

        Ok(true)
    }

    /// Stores `volume` (one level per channel, or one for all) for the next stream of `app`.
    /// Without any, the level kept so far stays and only the mute state changes.
    pub fn write(&mut self, app: &Identity, volume: &[u32], muted: bool) -> io::Result<bool> {
        if !addressable(app) || self.streams.len() >= MAX_STREAMS {
            return Ok(false);
        }

        let channels = if volume.is_empty() { 0 } else { CHANNELS };
        let mut level = Level {
            volume: spread(volume).take(channels).collect(),
            muted,
        };
        let earlier = self.streams.iter_mut().find_map(|stream| {
            let Purpose::Write {
                level, answered, ..
            } = &mut stream.purpose
            else {
                return None;
            };
            (stream.app == *app).then_some((stream.id, level, *answered))
        });

        match earlier {
            // The latest level takes the place of one that is still on its way.
            Some((id, current, answered)) => {
                if level.volume.is_empty() {
                    level.volume = std::mem::take(&mut current.volume);
                }
                *current = level;
                if answered {
                    self.publish(id)?;
                    self.check(id, MAX_CHECKS)?;
                }
            }
            None => self.open(
                app.clone(),
                Purpose::Write {
                    level,
                    answered: false,
                    serial: 0,
                },
            )?,
        }
        self.flush()?;

        Ok(true)
    }

    /// The list closed: readings end now, and writes finish. `answers` tells that this session
    /// manager restores levels at all; otherwise a write that waits would wait forever.
    pub fn finish(&mut self, answers: bool) -> io::Result<()> {
        let kept: Vec<u32> = self
            .streams
            .iter()
            .filter(|stream| match stream.purpose {
                Purpose::Write { answered, .. } => answered || answers,
                _ => false,
            })
            .map(|stream| stream.id)
            .collect();
        let ended = |stream: &Stream| match stream.purpose {
            Purpose::Check { writer, .. } => !kept.contains(&writer),
            _ => !kept.contains(&stream.id),
        };
        let ended: Vec<u32> = self
            .streams
            .iter()
            .filter(|s| ended(s))
            .map(|s| s.id)
            .collect();

        for id in ended {
            self.close(id)?;
        }

        self.flush()
    }

    pub fn take_events(&mut self) -> Vec<SessionEvent> {
        std::mem::take(&mut self.events)
    }

    /// The session manager gave stream `id` the level it keeps for the application.
    fn told(&mut self, id: u32, told: Level) -> io::Result<()> {
        let Some(stream) = self.streams.iter_mut().find(|stream| stream.id == id) else {
            return Ok(());
        };

        match &mut stream.purpose {
            Purpose::Read => {
                self.events.push(SessionEvent::Level {
                    app: stream.app.clone(),
                    volume: told.volume,
                    muted: told.muted,
                });
                self.close(id)
            }
            Purpose::Write { answered: true, .. } => Ok(()),
            Purpose::Write {
                answered, level, ..
            } => {
                *answered = true;
                if level.volume.is_empty() {
                    level.volume = spread(&told.volume).take(CHANNELS).collect();
                    self.events.push(SessionEvent::Level {
                        app: stream.app.clone(),
                        volume: told.volume,
                        muted: level.muted,
                    });
                }
                self.publish(id)?;
                self.check(id, MAX_CHECKS)
            }
            Purpose::Check { writer, left } => {
                let (writer, left) = (*writer, *left);
                self.checked(id, writer, left, &told)
            }
        }
    }

    fn checked(&mut self, id: u32, writer: u32, left: u8, told: &Level) -> io::Result<()> {
        self.close(id)?;
        let stream = self.streams.iter().find(|stream| stream.id == writer);
        let Some(Stream {
            app,
            purpose: Purpose::Write { level, .. },
            ..
        }) = stream
        else {
            return Ok(());
        };

        // Levels travel as rounded numbers.
        let stored = told.muted == level.muted
            && told.volume.len() == level.volume.len()
            && told
                .volume
                .iter()
                .zip(&level.volume)
                .all(|(told, wanted)| told.abs_diff(*wanted) <= 1);

        if stored {
            self.events.push(SessionEvent::Stored { app: app.clone() });
        } else if left > 0 {
            // The write was still on its way when this stream came up.
            return self.check(writer, left - 1);
        }

        self.close(writer)
    }

    /// Reads back what `writer` wrote, in place of a reading that is under way.
    fn check(&mut self, writer: u32, left: u8) -> io::Result<()> {
        let earlier = self.streams.iter().find(
            |stream| matches!(stream.purpose, Purpose::Check { writer: of, .. } if of == writer),
        );
        if let Some(id) = earlier.map(|stream| stream.id) {
            self.close(id)?;
        }

        let app = self
            .streams
            .iter()
            .find(|stream| stream.id == writer)
            .map(|stream| stream.app.clone());

        match app {
            Some(app) => self.open(app, Purpose::Check { writer, left }),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
