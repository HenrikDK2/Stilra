//! Volume and mute through the Pulse native protocol (PipeWire-Pulse).

use crate::{command::Command, reading::Reading};
use std::io;

use stilra_app::pulse::{AudioCommand, Client, volume_raw};

/// Percent per volume key press.
const STEP: i32 = 5;

/// Runs an audio command and returns what to show.
pub fn apply(client: &mut Client, command: &Command) -> io::Result<Reading> {
    let snapshot = &client.snapshot;
    let sink = snapshot.default_sink().ok_or(io::ErrorKind::NotFound);

    match command {
        Command::VolumeUp | Command::VolumeDown => {
            let sink = sink?;

            let step = if *command == Command::VolumeUp {
                STEP
            } else {
                -STEP
            };
            let target = (i32::from(sink.percent()) + step).clamp(0, 100) as u16;
            let was_muted = sink.muted && *command == Command::VolumeDown;

            if sink.muted && !was_muted {
                client.command(AudioCommand::Mute(false))?;
            }

            let raw = volume_raw(target);
            client.command(AudioCommand::Volume(raw))?;

            Ok(Reading::Volume {
                percent: target,
                muted: was_muted,
            })
        }
        Command::Mute => {
            let sink = sink?;
            let muted = !sink.muted;
            let shown = sink.percent();
            client.command(AudioCommand::Mute(muted))?;

            Ok(Reading::Volume {
                percent: shown,
                muted,
            })
        }
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}
