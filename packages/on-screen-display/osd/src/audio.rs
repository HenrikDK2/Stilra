//! Volume and mute through the Pulse native protocol (PipeWire-Pulse).

use crate::{command::Command, reading::Reading};
use std::io;

use stilra_app::pulse::{
    AudioCommand, Client, Endpoint, VolumeRounding, volume_percent, volume_raw,
};

/// Percent per volume key press.
const STEP: i32 = 5;

/// Mean channel volume in whole percent.
fn percent(sink: &Endpoint) -> i32 {
    let total: u64 = sink.volume.iter().map(|&volume| u64::from(volume)).sum();
    let mean = total / sink.volume.len().max(1) as u64;

    volume_percent(mean as u32, VolumeRounding::Nearest) as i32
}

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
            let target = (percent(sink) + step).clamp(0, 100) as u16;
            let was_muted = sink.muted && *command == Command::VolumeDown;

            if sink.muted && !was_muted {
                client.command(AudioCommand::Mute(false))?;
            }

            let raw = volume_raw(target, VolumeRounding::Down);
            client.command(AudioCommand::Volume(raw))?;

            Ok(Reading::Volume {
                percent: target,
                muted: was_muted,
            })
        }
        Command::Mute => {
            let sink = sink?;
            let muted = !sink.muted;
            let shown = percent(sink) as u16;
            client.command(AudioCommand::Mute(muted))?;

            Ok(Reading::Volume {
                percent: shown,
                muted,
            })
        }
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}
