//! Fake input devices for flows: FIFOs carrying raw `input_event` records.
//!
//! `WM_TEST_EVDEV` lists `kind:name:path` entries separated by commas, with
//! kind `touchpad`, `touchscreen`, `mouse` or `keyboard`. No real device is opened.

use super::{PadGeometry, Spec};
use crate::state::State;
use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::{fd::AsFd, unix::fs::OpenOptionsExt},
};

use stilra_input::{
    Raw,
    codes::EV_SYN,
    tablet::{PadAxes, TabletAxes},
    touchscreen::Range,
};

use stilra_sys::event::Poll;

/// Poll tokens of fake devices: `FIRST_TOKEN + index`.
const FIRST_TOKEN: u64 = 1 << 56;
const MAX_DEVICES: u64 = 16;

/// Size of one 64-bit Linux `struct input_event`.
const RECORD_BYTES: usize = 24;
const BATCH: usize = 32;
/// `O_NONBLOCK` on Linux.
const O_NONBLOCK: i32 = 0o4000;
/// Fake-device fence, carried as the otherwise unused Linux SYN_CONFIG event.
const SYN_CONFIG: u16 = 1;

/// Touchpad of fake devices: 100 mm by 60 mm at 10 units per millimetre.
const FAKE_PAD: PadGeometry = PadGeometry {
    width: 1000,
    vertical: Some(Range {
        minimum: 0,
        maximum: 600,
    }),
    units_per_mm_x: 10,
    units_per_mm_y: 10,
};

const FAKE_SCREEN: Range = Range {
    minimum: 0,
    maximum: 1000,
};

/// Whether `token` belongs to a fake device.
pub(crate) fn owns(token: u64) -> bool {
    (FIRST_TOKEN..FIRST_TOKEN + MAX_DEVICES).contains(&token)
}

impl State {
    /// Opens the fake devices of `WM_TEST_EVDEV`, if set.
    pub(crate) fn open_fake_input(&mut self, poll: &Poll) -> io::Result<()> {
        self.seat.fake_input = FakeDevices::open(poll, self)?;

        Ok(())
    }

    pub(crate) fn read_fake_input(&mut self, token: u64) -> io::Result<()> {
        let Some(mut fake) = self.seat.fake_input.take() else {
            return Ok(());
        };

        let result = fake.ready(token, self);
        self.seat.fake_input = Some(fake);

        result
    }
}

pub(crate) struct FakeDevices {
    pipes: Vec<(File, usize)>,
}

impl FakeDevices {
    /// Opens the devices named by `WM_TEST_EVDEV`, if set.
    fn open(poll: &Poll, state: &mut State) -> io::Result<Option<Self>> {
        let Some(spec) = stilra_os::fixture_var("WM_TEST_EVDEV") else {
            return Ok(None);
        };

        let mut pipes = Vec::new();

        for entry in spec.to_string_lossy().split(',').take(MAX_DEVICES as usize) {
            let mut parts = entry.splitn(3, ':');
            let (Some(kind), Some(name), Some(path)) = (parts.next(), parts.next(), parts.next())
            else {
                return Err(io::Error::other(format!("bad WM_TEST_EVDEV entry {entry}")));
            };

            let spec = match kind {
                "touchpad" => Spec::Touchpad(FAKE_PAD),
                "touchscreen" => Spec::Touchscreen {
                    x: FAKE_SCREEN,
                    y: FAKE_SCREEN,
                    single: false,
                },
                "mouse" => Spec::Mouse,
                "absolute-mouse" => Spec::AbsoluteMouse([FAKE_SCREEN; 2]),
                "tablet" => Spec::Tablet(TabletAxes {
                    x: FAKE_SCREEN,
                    y: FAKE_SCREEN,
                    pressure: Some(FAKE_SCREEN),
                }),
                "tablet-pad" => Spec::TabletPad(PadAxes {
                    buttons: 0b1111,
                    axes: [
                        Some(Range {
                            minimum: 0,
                            maximum: 999,
                        }),
                        None,
                        Some(FAKE_SCREEN),
                        Some(FAKE_SCREEN),
                    ],
                }),
                "keyboard" => Spec::Keyboard,
                "keyboard-mouse" => Spec::KeyboardMouse,
                _ => return Err(io::Error::other(format!("bad device kind {kind}"))),
            };

            // Read and write access keeps the FIFO from ever reporting end of file.
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(O_NONBLOCK)
                .open(path)?;
            poll.watch(file.as_fd(), FIRST_TOKEN + pipes.len() as u64)?;
            pipes.push((file, state.add_input_device(name, spec)));
        }

        Ok(Some(Self { pipes }))
    }

    /// Reads every record waiting in the FIFO behind `token` and applies it.
    fn ready(&mut self, token: u64, state: &mut State) -> io::Result<()> {
        let Some((file, id)) = self.pipes.get_mut((token - FIRST_TOKEN) as usize) else {
            return Ok(());
        };

        let mut bytes = [0u8; RECORD_BYTES * BATCH];
        let mut records = [Raw::default(); BATCH];

        loop {
            let read = match file.read(&mut bytes) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
                Ok(0) => return Ok(()),
                Ok(read) => read,
            };

            let count = read / RECORD_BYTES;

            for (record, chunk) in records.iter_mut().zip(bytes.as_chunks::<RECORD_BYTES>().0) {
                *record = decode(chunk);
            }

            state.device_records(*id, &records[..count]);

            for record in &records[..count] {
                if record.kind == EV_SYN && record.code == SYN_CONFIG {
                    eprintln!("fake input applied");
                }
            }
        }
    }
}

/// Reads a `struct input_event`: seconds, microseconds, type, code, value.
pub(crate) fn decode(chunk: &[u8; RECORD_BYTES]) -> Raw {
    let word = |at: usize| i64::from_ne_bytes(chunk[at..at + 8].try_into().unwrap_or_default());
    let half = |at: usize| u16::from_ne_bytes(chunk[at..at + 2].try_into().unwrap_or_default());

    Raw {
        time_us: (word(0) * 1_000_000 + word(8)) as u64,
        kind: half(16),
        code: half(18),
        value: i32::from_ne_bytes(chunk[20..24].try_into().unwrap_or_default()),
    }
}
