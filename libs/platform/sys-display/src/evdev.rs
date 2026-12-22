//! Linux evdev input records and capability discovery.
use crate::device::INPUT_MAJOR;
use stilra_sys::syscall::{O_NONBLOCK, io_read, io_write, ioctl};

mod kind;

pub(crate) use kind::keyboard_node;
pub use kind::{AbsoluteRange, Kind, keyboard_code};

use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd},
        unix::fs::OpenOptionsExt,
    },
    path::Path,
};

const ENODEV: i32 = 19;

// linux/input.h ioctl type and request numbers. Read requests encode the
// caller's buffer length, so they are built per call with `io_read`.
const EVDEV_IOCTL_TYPE: u8 = b'E';
const EVIOCGID_NUMBER: usize = 0x02;
const EVIOCGNAME_NUMBER: usize = 0x06;
const EVIOCGPROP_NUMBER: usize = 0x09;
const EVIOCGKEY_NUMBER: usize = 0x18;
const EVIOCGLED_NUMBER: usize = 0x19;
const EVIOCGSW_NUMBER: usize = 0x1b;
/// `EVIOCGBIT(ev, len)` uses request number `0x20 + ev`.
const EVIOCGBIT_NUMBER_BASE: usize = 0x20;
/// `EVIOCGRAB = _IOW('E', 0x90, int)`.
const EVIOCGRAB: usize = io_write(EVDEV_IOCTL_TYPE, 0x90, size_of::<i32>());
const _: () = assert!(EVIOCGRAB == 0x4004_4590);
// EVIOCGBIT(EV_KEY, 96) as built by `Device::query`.
const _: () = assert!(io_read(EVDEV_IOCTL_TYPE, EVIOCGBIT_NUMBER_BASE + EV_KEY, 96) == 0x8060_4521);

// linux/input-event-codes.h event types, key and axis codes.
const EV_KEY: usize = 0x01;
const EV_REL: usize = 0x02;
const EV_ABS: usize = 0x03;
const EV_LED: usize = 0x11;
/// Set while the lid of a laptop is closed.
pub(crate) const SW_LID: usize = 0;
const LED_NUML: usize = 0;
const LED_CAPSL: usize = 1;
const KEY_A: usize = 30;
const REL_X: usize = 0x00;
const REL_Y: usize = 0x01;
const ABS_X: usize = 0x00;
const ABS_Y: usize = 0x01;
const ABS_MT_POSITION_X: usize = 0x35;
const ABS_MT_POSITION_Y: usize = 0x36;

/// Linux KEY_CNT, including interleaved BTN_* ranges.
pub const KEY_COUNT: usize = 768;
const KEY_BITMAP_BYTES: usize = KEY_COUNT / 8;
/// One 64-bit word, enough for every relative axis.
const RELATIVE_BITMAP_BYTES: usize = 8;
/// `ABS_CNT / 8`: one bit per absolute axis.
const ABSOLUTE_BITMAP_BYTES: usize = 8;
/// Device name buffer, including the NUL terminator.
const NAME_BUFFER_BYTES: usize = 256;

/// linux/input.h, struct input_event (LP64 timeval).
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
pub struct InputEvent {
    pub seconds: i64,
    pub microseconds: i64,
    pub kind: u16,
    pub code: u16,
    pub value: i32,
}

/// linux/input.h, struct input_id.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
pub struct InputId {
    pub bustype: u16,
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
}

/// An open, nonblocking `/dev/input/event*` character device.
pub struct Device(File, bool);

impl AsFd for Device {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Device {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::open_access(path, false)
    }

    fn open_access(path: impl AsRef<Path>, write: bool) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(write)
            .custom_flags(O_NONBLOCK)
            .open(path)?;
        Self::from_file(file)
    }

    /// Adopt an evdev file description leased by the session manager.
    pub fn from_file(file: File) -> io::Result<Self> {
        const SET_CLOCK: usize = io_write(EVDEV_IOCTL_TYPE, 0xa0, size_of::<i32>());
        stilra_sys::inherit::nonblocking(&file)?;
        super::device::check_node(&file, INPUT_MAJOR)?;

        let clock = stilra_sys::time::CLOCK_MONOTONIC;
        // SAFETY: EVIOCSCLOCKID reads one initialized clock id from this pointer.
        let monotonic =
            crate::retry_eintr(|| unsafe { ioctl(file.as_raw_fd(), SET_CLOCK, &clock) }).is_ok();

        Ok(Self(file, monotonic))
    }

    /// Kernel event time on CLOCK_MONOTONIC if the device accepted that clock.
    pub fn event_timestamp_ns(&self, event: &InputEvent) -> Option<u64> {
        self.1.then(|| timestamp_ns(event)).flatten()
    }

    /// Metadata of the open node, which can differ from a replacement at its path.
    pub fn metadata(&self) -> io::Result<std::fs::Metadata> {
        self.0.metadata()
    }

    /// Run the evdev read request `number`, which fills `buffer`.
    fn query(&self, number: usize, buffer: &mut [u8]) -> io::Result<usize> {
        if number > 0xff {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid evdev ioctl number",
            ));
        }
        let request = io_read(EVDEV_IOCTL_TYPE, number, buffer.len());

        // SAFETY: private callers pass evdev read request numbers, and the
        // request encodes the length of `buffer`, so the kernel writes at
        // most that many bytes into this live, writable slice.
        let written = crate::retry_eintr(|| unsafe {
            ioctl(self.0.as_raw_fd(), request, buffer.as_mut_ptr())
        })?;

        Ok(written as usize)
    }

    pub fn identity(&self) -> io::Result<InputId> {
        let mut bytes = [0; size_of::<InputId>()];
        self.query(EVIOCGID_NUMBER, &mut bytes)?;

        let field = |offset: usize| u16::from_ne_bytes([bytes[offset], bytes[offset + 1]]);

        Ok(InputId {
            bustype: field(0),
            vendor: field(2),
            product: field(4),
            version: field(6),
        })
    }

    pub fn name(&self) -> io::Result<String> {
        let mut bytes = [0; NAME_BUFFER_BYTES];
        self.query(EVIOCGNAME_NUMBER, &mut bytes)?;

        let length = bytes
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(bytes.len());

        Ok(String::from_utf8_lossy(&bytes[..length]).into_owned())
    }

    pub fn capabilities(&self) -> io::Result<Capabilities> {
        let mut capabilities = Capabilities {
            keys: [0; KEY_BITMAP_BYTES],
            relative: [0; RELATIVE_BITMAP_BYTES],
            absolute: [0; ABSOLUTE_BITMAP_BYTES],
            properties: [0; 4],
        };

        self.query(EVIOCGBIT_NUMBER_BASE + EV_KEY, &mut capabilities.keys)?;
        self.query(EVIOCGBIT_NUMBER_BASE + EV_REL, &mut capabilities.relative)?;
        self.query(EVIOCGBIT_NUMBER_BASE + EV_ABS, &mut capabilities.absolute)?;
        // Older drivers can lack property bits; capability checks still work.
        let _ = self.query(EVIOCGPROP_NUMBER, &mut capabilities.properties);

        Ok(capabilities)
    }

    /// Bitmap of keys currently held down, indexed by key code.
    pub fn key_state(&self) -> io::Result<[u8; KEY_BITMAP_BYTES]> {
        let mut keys = [0; KEY_BITMAP_BYTES];
        self.query(EVIOCGKEY_NUMBER, &mut keys)?;

        Ok(keys)
    }

    /// Kernel state of the keyboard's Num Lock LED, if the device has one.
    pub fn num_lock_led(&self) -> io::Result<Option<bool>> {
        self.lock_led(LED_NUML)
    }

    /// Kernel state of the keyboard's Caps Lock LED, if the device has one.
    pub fn caps_lock_led(&self) -> io::Result<Option<bool>> {
        self.lock_led(LED_CAPSL)
    }

    fn lock_led(&self, code: usize) -> io::Result<Option<bool>> {
        let mut leds = [0; 8];
        self.query(EVIOCGBIT_NUMBER_BASE + EV_LED, &mut leds)?;

        if !has_code(&leds, code) {
            return Ok(None);
        }

        leds.fill(0);
        self.query(EVIOCGLED_NUMBER, &mut leds)?;

        Ok(Some(has_code(&leds, code)))
    }

    /// Sets Num Lock on the grabbed keyboard and confirms its kernel LED state.
    pub fn set_num_lock_led(&self, enabled: bool) -> io::Result<Option<bool>> {
        let events = [
            InputEvent {
                kind: EV_LED as u16,
                code: LED_NUML as u16,
                value: i32::from(enabled),
                ..InputEvent::default()
            },
            InputEvent::default(), // SYN_REPORT
        ];
        // SAFETY: InputEvent consists of initialized integers with no padding.
        let bytes = unsafe {
            std::slice::from_raw_parts(events.as_ptr().cast(), std::mem::size_of_val(&events))
        };

        (&self.0).write_all(bytes)?;

        self.num_lock_led()
    }

    /// Whether the switch of a laptop's lid says that it is closed.
    pub fn lid_closed(&self) -> io::Result<bool> {
        let mut switches = [0; 8];
        self.query(EVIOCGSW_NUMBER, &mut switches)?;

        Ok(has_code(&switches, SW_LID))
    }

    /// An evdev read reports ENODEV after device removal or client revocation.
    pub fn disconnected(error: &io::Error) -> bool {
        error.raw_os_error() == Some(ENODEV)
    }

    /// Fill `events` with whole records and return how many were read.
    pub fn read_events(&self, events: &mut [InputEvent]) -> io::Result<usize> {
        // SAFETY: input_event consists only of integers with no padding, so
        // any bytes are a valid value. The byte view covers exactly `events`
        // and ends before the records are interpreted.
        let bytes = unsafe {
            std::slice::from_raw_parts_mut(
                events.as_mut_ptr().cast(),
                std::mem::size_of_val(events),
            )
        };

        let read = (&self.0).read(bytes)?;

        if !read.is_multiple_of(size_of::<InputEvent>()) {
            return Err(io::Error::other("partial input_event"));
        }

        Ok(read / size_of::<InputEvent>())
    }

    /// Exclusively routes events to this fd until released or closed.
    /// Only use on a dedicated seat.
    pub fn grab(&self, enable: bool) -> io::Result<()> {
        // SAFETY: EVIOCGRAB takes its integer argument by value, not a pointer.
        crate::retry_eintr(|| unsafe {
            ioctl(self.0.as_raw_fd(), EVIOCGRAB, usize::from(enable))
        })?;
        Ok(())
    }
}

/// Supported event codes as kernel bitmaps: bit `code % 8` of byte `code / 8`.
pub struct Capabilities {
    pub keys: [u8; KEY_BITMAP_BYTES],
    pub relative: [u8; RELATIVE_BITMAP_BYTES],
    pub absolute: [u8; ABSOLUTE_BITMAP_BYTES],
    properties: [u8; 4],
}

fn timestamp_ns(event: &InputEvent) -> Option<u64> {
    let seconds = u64::try_from(event.seconds).ok()?;
    let micros = u64::try_from(event.microseconds).ok()?;
    if micros >= 1_000_000 {
        return None;
    }

    seconds
        .checked_mul(1_000_000_000)?
        .checked_add(micros * 1_000)
}

fn has_code(bitmap: &[u8], code: usize) -> bool {
    bitmap
        .get(code / 8)
        .is_some_and(|byte| byte & (1 << (code % 8)) != 0)
}

impl Capabilities {
    /// A device with `KEY_A` counts as a keyboard.
    pub fn keyboard(&self) -> bool {
        has_code(&self.keys, KEY_A)
    }

    /// Relative X/Y, absolute X/Y or multitouch X/Y positions.
    pub fn pointer(&self) -> bool {
        let relative = has_code(&self.relative, REL_X) && has_code(&self.relative, REL_Y);
        let absolute = has_code(&self.absolute, ABS_X) && has_code(&self.absolute, ABS_Y);
        let multitouch = has_code(&self.absolute, ABS_MT_POSITION_X)
            && has_code(&self.absolute, ABS_MT_POSITION_Y);

        relative || absolute || multitouch
    }
}
