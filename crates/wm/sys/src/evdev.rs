//! Linux evdev input records and capability discovery.
use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd},
        unix::fs::OpenOptionsExt,
    },
    path::Path,
};
unsafe extern "C" {
    fn ioctl(fd: i32, request: usize, ...) -> i32;
}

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

pub struct Device(File);
impl AsFd for Device {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Device {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(0o4000)
            .open(path)?;
        super::device::check_node(&file, 13)?;
        Ok(Self(file))
    }

    fn query(&self, nr: usize, buf: &mut [u8]) -> io::Result<usize> {
        let request = 0x80004500 | nr | (buf.len() << 16);
        // SAFETY: private callers supply fixed evdev read commands and initialized writable storage of encoded size.
        let n = unsafe { ioctl(self.0.as_raw_fd(), request, buf.as_mut_ptr()) };
        if n < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }

    pub fn identity(&self) -> io::Result<InputId> {
        let mut b = [0; 8];
        self.query(2, &mut b)?;
        let word = |i: usize| u16::from_ne_bytes([b[i], b[i + 1]]);
        Ok(InputId {
            bustype: word(0),
            vendor: word(2),
            product: word(4),
            version: word(6),
        })
    }

    pub fn name(&self) -> io::Result<String> {
        let mut b = [0; 256];
        self.query(6, &mut b)?;
        Ok(
            String::from_utf8_lossy(&b[..b.iter().position(|v| *v == 0).unwrap_or(b.len())])
                .into_owned(),
        )
    }

    pub fn capabilities(&self) -> io::Result<Capabilities> {
        let mut c = Capabilities {
            keys: [0; 96],
            relative: [0; 8],
            absolute: [0; 8],
        };
        self.query(0x21, &mut c.keys)?;
        self.query(0x22, &mut c.relative)?;
        self.query(0x23, &mut c.absolute)?;
        Ok(c)
    }

    pub fn key_state(&self) -> io::Result<[u8; 96]> {
        let mut keys = [0; 96];
        self.query(0x18, &mut keys)?;
        Ok(keys)
    }

    pub fn read_events(&self, events: &mut [InputEvent]) -> io::Result<usize> {
        // SAFETY: input_event has no padding and consists entirely of integers. Borrow ends before interpreting records.
        let bytes = unsafe {
            std::slice::from_raw_parts_mut(
                events.as_mut_ptr().cast(),
                std::mem::size_of_val(events),
            )
        };
        let n = (&self.0).read(bytes)?;
        if !n.is_multiple_of(size_of::<InputEvent>()) {
            return Err(io::Error::other("partial input_event"));
        }
        Ok(n / size_of::<InputEvent>())
    }

    /// Exclusively routes events to this fd until released or closed. Only use on a dedicated seat.
    pub fn grab(&self, enable: bool) -> io::Result<()> {
        // SAFETY: EVIOCGRAB takes an integer value directly.
        if unsafe { ioctl(self.0.as_raw_fd(), 0x40044590, usize::from(enable)) } < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

pub struct Capabilities {
    pub keys: [u8; 96],
    pub relative: [u8; 8],
    pub absolute: [u8; 8],
}

impl Capabilities {
    pub fn keyboard(&self) -> bool {
        self.keys[30 / 8] & (1 << (30 % 8)) != 0
    } // KEY_A

    pub fn pointer(&self) -> bool {
        self.relative[0] & 3 == 3 || self.absolute[0] & 3 == 3 || self.absolute[6] & 0x60 == 0x60
    }
}
