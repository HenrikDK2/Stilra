//! A fake touchpad: a FIFO the compositor reads like an `/dev/input/event*` node
//! (port of scripts/fixtures/input_devices.Pad).

use crate::common::Result;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;

const EV_SYN: u16 = 0;
const EV_ABS: u16 = 3;
const ABS_MT_SLOT: u16 = 0x2F;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;

/// `(slot, x, y)` of one finger.
pub type Finger = (i32, i32, i32);

pub struct Pad {
    file: File,
    ids: i32,
}

/// One `struct input_event` with a caller-chosen time stamp.
fn record(time_us: u64, kind: u16, code: u16, value: i32) -> [u8; 24] {
    let mut bytes = [0; 24];
    bytes[..8].copy_from_slice(&(time_us / 1_000_000).to_le_bytes());
    bytes[8..16].copy_from_slice(&(time_us % 1_000_000).to_le_bytes());
    bytes[16..18].copy_from_slice(&kind.to_le_bytes());
    bytes[18..20].copy_from_slice(&code.to_le_bytes());
    bytes[20..].copy_from_slice(&value.to_le_bytes());

    bytes
}

impl Pad {
    pub fn open(path: &Path) -> Result<Pad> {
        let file = OpenOptions::new()
            .write(true)
            .open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;

        Ok(Pad { file, ids: 0 })
    }

    /// Write events followed by a frame end in one syscall.
    fn send(&mut self, time_us: u64, events: &[(u16, u16, i32)]) -> Result<()> {
        let mut data = Vec::with_capacity(24 * (events.len() + 1));

        for (kind, code, value) in events.iter().chain(&[(EV_SYN, 0, 0)]) {
            data.extend_from_slice(&record(time_us, *kind, *code, *value));
        }

        self.file.write_all(&data).map_err(|e| e.to_string())
    }

    /// Touch down fingers in one frame.
    pub fn down(&mut self, time_us: u64, fingers: &[Finger]) -> Result<()> {
        let mut events = Vec::new();

        for (slot, x, y) in fingers {
            self.ids += 1;
            events.extend([
                (EV_ABS, ABS_MT_SLOT, *slot),
                (EV_ABS, ABS_MT_TRACKING_ID, self.ids),
                (EV_ABS, ABS_MT_POSITION_X, *x),
                (EV_ABS, ABS_MT_POSITION_Y, *y),
            ]);
        }

        self.send(time_us, &events)
    }

    /// Move fingers in one frame.
    pub fn motion(&mut self, time_us: u64, fingers: &[Finger]) -> Result<()> {
        let mut events = Vec::new();

        for (slot, x, y) in fingers {
            events.extend([
                (EV_ABS, ABS_MT_SLOT, *slot),
                (EV_ABS, ABS_MT_POSITION_X, *x),
                (EV_ABS, ABS_MT_POSITION_Y, *y),
            ]);
        }

        self.send(time_us, &events)
    }

    /// Lift the fingers in `slots`.
    pub fn up(&mut self, time_us: u64, slots: &[i32]) -> Result<()> {
        let mut events = Vec::new();

        for slot in slots {
            events.extend([
                (EV_ABS, ABS_MT_SLOT, *slot),
                (EV_ABS, ABS_MT_TRACKING_ID, -1),
            ]);
        }

        self.send(time_us, &events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_are_input_events() {
        let bytes = record(3_000_007, 3, 0x35, -5);

        assert_eq!(&bytes[..8], &3u64.to_le_bytes());
        assert_eq!(&bytes[8..16], &7u64.to_le_bytes());
        assert_eq!(&bytes[16..18], &3u16.to_le_bytes());
        assert_eq!(&bytes[20..], &(-5i32).to_le_bytes());
    }
}
