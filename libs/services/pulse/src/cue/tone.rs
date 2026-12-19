//! Generated fallback tones as 16-bit mono PCM WAV.

use super::Cue;
use std::{f32::consts::TAU, fs::OpenOptions, io, io::Write, path::Path};

const RATE: u32 = 22_050;
const SECONDS: f32 = 0.16;
const AMPLITUDE: f32 = 0.35;
const LOW: f32 = 440.0;
const HIGH: f32 = 880.0;

/// Frequency sweep: down for mute, up for unmute.
fn sweep(cue: Cue) -> (f32, f32) {
    match cue {
        Cue::Muted => (HIGH, LOW),
        Cue::Unmuted => (LOW, HIGH),
    }
}

/// The complete WAV file for a cue.
pub fn wav(cue: Cue) -> Vec<u8> {
    let (from, to) = sweep(cue);
    let count = (RATE as f32 * SECONDS) as usize;
    let mut phase = 0.0_f32;
    let mut data = Vec::with_capacity(count * 2);

    for index in 0..count {
        let position = index as f32 / count as f32;
        let envelope = (position * 12.0).min(1.0) * ((1.0 - position) * 12.0).min(1.0);
        phase += TAU * (from + (to - from) * position) / RATE as f32;
        let sample = (phase.sin() * envelope * AMPLITUDE * f32::from(i16::MAX)) as i16;
        data.extend_from_slice(&sample.to_le_bytes());
    }

    let mut file = Vec::with_capacity(44 + data.len());
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16_u32.to_le_bytes());
    file.extend_from_slice(&1_u16.to_le_bytes());
    file.extend_from_slice(&1_u16.to_le_bytes());
    file.extend_from_slice(&RATE.to_le_bytes());
    file.extend_from_slice(&(RATE * 2).to_le_bytes());
    file.extend_from_slice(&2_u16.to_le_bytes());
    file.extend_from_slice(&16_u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&(data.len() as u32).to_le_bytes());
    file.extend_from_slice(&data);

    file
}

/// Writes the tone to a new file; an existing file or symlink is an error.
pub fn write(path: &Path, cue: Cue) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?
        .write_all(&wav(cue))
}
