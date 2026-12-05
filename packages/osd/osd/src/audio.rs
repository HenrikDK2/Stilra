//! Volume and mute through the Pulse native protocol (PipeWire-Pulse).

use crate::{command::Command, reading::Reading};
use std::{io, os::fd::BorrowedFd};

use stilra_pulse::{AudioCommand, Client, Endpoint};

/// Pulse volume at 100 percent.
const UNITY: u64 = 65536;

/// Percent per volume key press.
const STEP: i32 = 5;

/// A Pulse connection that tracks sinks and sources.
pub struct Audio {
    client: Client,
}

/// Mean channel volume in whole percent.
fn percent(sink: &Endpoint) -> i32 {
    let total: u64 = sink.volume.iter().map(|&volume| u64::from(volume)).sum();
    let mean = total / sink.volume.len().max(1) as u64;

    ((mean * 100 + UNITY / 2) / UNITY) as i32
}

impl Audio {
    /// `None` when no Pulse socket accepts the connection.
    pub fn connect() -> Option<Self> {
        let path = stilra_pulse::path()?;
        let client = Client::connect(&path).ok()?;

        Some(Self { client })
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.client.fd()
    }

    pub fn wants_write(&self) -> bool {
        self.client.wants_write()
    }

    /// Reads ready packets and flushes queued ones.
    pub fn dispatch(&mut self) -> io::Result<()> {
        self.client.dispatch()?;

        Ok(())
    }

    /// Sinks and sources are known: commands can run.
    pub fn ready(&self) -> bool {
        self.client.snapshot.available
    }

    /// Runs an audio command and returns what to show.
    pub fn apply(&mut self, command: &Command) -> io::Result<Reading> {
        let snapshot = &self.client.snapshot;
        let sink = snapshot.default_sink().ok_or(io::ErrorKind::NotFound);

        match command {
            Command::VolumeUp | Command::VolumeDown => {
                let sink = sink?;

                let step = if *command == Command::VolumeUp {
                    STEP
                } else {
                    -STEP
                };
                let target = (percent(sink) + step).clamp(0, 100) as u16;
                let was_muted = sink.muted && *command == Command::VolumeDown;

                if sink.muted && !was_muted {
                    self.client.command(AudioCommand::Mute(false))?;
                }

                let raw = u32::from(target) * UNITY as u32 / 100;
                self.client.command(AudioCommand::Volume(raw))?;

                Ok(Reading::Volume {
                    percent: target,
                    muted: was_muted,
                })
            }
            Command::Mute => {
                let sink = sink?;
                let muted = !sink.muted;
                let shown = percent(sink) as u16;
                self.client.command(AudioCommand::Mute(muted))?;

                Ok(Reading::Volume {
                    percent: shown,
                    muted,
                })
            }
            Command::MicMute => {
                let source = snapshot.default_source().ok_or(io::ErrorKind::NotFound)?;
                let muted = !source.muted;
                self.client.command(AudioCommand::SourceMute {
                    index: source.index,
                    mute: muted,
                })?;

                Ok(Reading::Microphone { muted })
            }
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }
}
