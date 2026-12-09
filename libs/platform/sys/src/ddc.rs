//! DDC/CI brightness read (VCP 0x10): read-only, on a helper thread.
//!
//! Access surface (security review): the only bytes ever written to the monitor are
//! [`GET_BRIGHTNESS`], a constant "Get VCP Feature 0x10" request to I2C address 0x37.
//! No function builds another request and `Bus::write` is never called with anything else,
//! so the compositor cannot change a monitor setting. Replies are length-, checksum-,
//! opcode- and VCP-code-checked before any byte is used. The device node is derived only
//! from the connector's own `ddc` sysfs link, never from a caller-supplied path.
//!
//! I/O blocks in the kernel and cannot be cancelled, so it runs on a helper thread that
//! the caller never waits on; a hung monitor costs one parked thread and a timeout reading.
use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, mpsc},
    thread,
    time::Duration,
};

/// DDC/CI slave address on the monitor's I2C bus (7-bit; the 8-bit form is 0x6E).
const SLAVE: usize = 0x37;
/// `I2C_SLAVE` ioctl request, linux/i2c-dev.h.
const I2C_SLAVE: usize = 0x0703;
/// Source address byte the monitor puts first in a reply.
const REPLY_SOURCE: u8 = 0x6E;
/// Virtual host address folded into the checksum of every reply.
const HOST: u8 = 0x50;
/// The VCP code read: luminance.
const VCP_BRIGHTNESS: u8 = 0x10;
/// Opcode of a Get VCP Feature reply.
const GET_REPLY: u8 = 0x02;

/// "Get VCP Feature 0x10": source 0x51, length 0x82, opcode 0x01, code, checksum.
pub const GET_BRIGHTNESS: [u8; 5] = [0x51, 0x82, 0x01, VCP_BRIGHTNESS, 0xAC];

/// Time the monitor needs between request and reply (VESA DDC/CI: at least 40 ms).
const REPLY_DELAY: Duration = Duration::from_millis(50);
/// A whole read, including retries, is abandoned after this.
const TIMEOUT: Duration = Duration::from_secs(3);
const ATTEMPTS: usize = 3;

/// A monitor's luminance setting as VCP 0x10 reports it, in the monitor's own units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Brightness {
    pub value: u16,
    pub max: u16,
}

/// One I2C slave: whole-message writes and reads.
pub trait Bus {
    fn write(&mut self, bytes: &[u8]) -> io::Result<()>;
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize>;
}

/// Why a reply was rejected.
#[derive(Debug, PartialEq, Eq)]
pub enum ReplyError {
    /// The monitor had nothing to say (`6E 80 BE`) or sent nothing.
    Null,
    Short,
    Length,
    Checksum,
    Opcode,
    Code,
    /// The monitor does not implement VCP 0x10.
    Unsupported,
    Max,
}

impl ReplyError {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Null => "null message",
            Self::Short => "short reply",
            Self::Length => "bad length byte",
            Self::Checksum => "bad checksum",
            Self::Opcode => "unexpected opcode",
            Self::Code => "reply for another VCP code",
            Self::Unsupported => "VCP 0x10 unsupported",
            Self::Max => "maximum is zero or below value",
        }
    }
}

/// Validate and decode a Get VCP Feature reply for VCP 0x10.
pub fn parse_reply(bytes: &[u8]) -> Result<Brightness, ReplyError> {
    match bytes {
        [] | [REPLY_SOURCE, 0x80, ..] => return Err(ReplyError::Null),
        [first, ..] if *first != REPLY_SOURCE => return Err(ReplyError::Length),
        _ => {}
    }

    let length = usize::from(*bytes.get(1).ok_or(ReplyError::Short)?);

    if length & 0x80 == 0 || length & 0x7F != 8 {
        return Err(ReplyError::Length);
    }

    let reply: &[u8; 11] = bytes
        .get(..11)
        .and_then(|reply| reply.try_into().ok())
        .ok_or(ReplyError::Short)?;

    if reply.iter().fold(HOST, |sum, byte| sum ^ byte) != 0 {
        return Err(ReplyError::Checksum);
    }

    if reply[2] != GET_REPLY {
        return Err(ReplyError::Opcode);
    }

    if reply[3] != 0 {
        return Err(ReplyError::Unsupported);
    }

    if reply[4] != VCP_BRIGHTNESS {
        return Err(ReplyError::Code);
    }

    let word = |at: usize| u16::from_be_bytes([reply[at], reply[at + 1]]);
    let (max, value) = (word(6), word(8));

    if max == 0 || value > max {
        return Err(ReplyError::Max);
    }

    Ok(Brightness { value, max })
}

/// Request VCP 0x10 and decode the reply; retries a null or short reply.
pub fn read_brightness(bus: &mut impl Bus, delay: Duration) -> Result<Brightness, String> {
    let mut last = "no reply".to_owned();

    for _ in 0..ATTEMPTS {
        bus.write(&GET_BRIGHTNESS)
            .map_err(|error| format!("write: {error}"))?;
        thread::sleep(delay);
        let mut reply = [0u8; 32];
        let got = bus
            .read(&mut reply)
            .map_err(|error| format!("read: {error}"))?;

        match parse_reply(&reply[..got.min(reply.len())]) {
            Ok(brightness) => return Ok(brightness),
            Err(error @ (ReplyError::Null | ReplyError::Short)) => last = error.as_str().into(),
            Err(error) => return Err(error.as_str().into()),
        }
    }

    Err(last)
}

/// `/dev/i2c-N` with the DDC/CI slave address selected.
struct Device(File);

impl Bus for Device {
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)
    }

    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.0.read(into)
    }
}

fn open(node: &Path) -> io::Result<Device> {
    let file = OpenOptions::new().read(true).write(true).open(node)?;
    // SAFETY: `file` owns a valid descriptor for the call; `I2C_SLAVE` takes the slave
    // address by value and reads no memory.
    let result = unsafe { crate::syscall::ioctl(file.as_raw_fd(), I2C_SLAVE, SLAVE) };
    crate::syscall::check(result)?;

    Ok(Device(file))
}

/// `/dev/i2c-N` for an `i2c-N` path, else `None`.
fn node_of(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let number = name.strip_prefix("i2c-")?;

    number
        .parse::<u32>()
        .ok()
        .map(|_| Path::new("/dev").join(name))
}

/// The `/dev/i2c-N` node of connector `connector` (`DP-1`) under the DRM sysfs `root`.
pub fn adapter_node(root: &Path, connector: &str) -> Result<PathBuf, String> {
    let suffix = format!("-{connector}");
    let entry = std::fs::read_dir(root)
        .map_err(|error| format!("{}: {error}", root.display()))?
        .flatten()
        .find(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("card") && name.ends_with(&suffix)
        })
        .ok_or_else(|| format!("no DRM connector {connector}"))?;

    let ddc = std::fs::canonicalize(entry.path().join("ddc"))
        .map_err(|_| format!("{connector}: no ddc adapter"))?;

    // DisplayPort connectors link the AUX channel, whose i2c adapter is a child.
    node_of(&ddc)
        .or_else(|| {
            std::fs::read_dir(&ddc)
                .ok()?
                .flatten()
                .find_map(|child| node_of(&child.path()))
        })
        .ok_or_else(|| format!("{connector}: ddc link has no i2c adapter"))
}

/// Run `job` on a thread and give up after `timeout`; the thread is left to finish alone.
pub fn with_timeout<T: Send + 'static>(
    timeout: Duration,
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (send, receive) = mpsc::channel();
    thread::Builder::new()
        .name("ddc-io".into())
        .spawn(move || {
            let _ = send.send(job());
        })
        .map_err(|error| format!("thread: {error}"))?;

    receive
        .recv_timeout(timeout)
        .map_err(|_| "timeout".to_owned())?
}

/// State of the background read of one connector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    Pending,
    Done(Result<Brightness, String>),
}

fn readings() -> &'static Mutex<HashMap<String, Reading>> {
    static READINGS: OnceLock<Mutex<HashMap<String, Reading>>> = OnceLock::new();
    READINGS.get_or_init(Mutex::default)
}

/// Start the read of `connector` once and return the latest state; never blocks.
pub fn request(connector: &str) -> Reading {
    let Ok(mut held) = readings().lock() else {
        return Reading::Done(Err("lock poisoned".into()));
    };

    if let Some(reading) = held.get(connector) {
        return reading.clone();
    }

    held.insert(connector.to_owned(), Reading::Pending);
    let name = connector.to_owned();
    let spawned = thread::Builder::new().name("ddc".into()).spawn(move || {
        let result = adapter_node(Path::new("/sys/class/drm"), &name).and_then(|node| {
            with_timeout(TIMEOUT, move || {
                let mut device =
                    open(&node).map_err(|error| format!("{}: {error}", node.display()))?;
                read_brightness(&mut device, REPLY_DELAY)
            })
        });

        if let Ok(mut held) = readings().lock() {
            held.insert(name, Reading::Done(result));
        }
    });

    match spawned {
        Ok(_) => Reading::Pending,
        Err(error) => Reading::Done(Err(format!("thread: {error}"))),
    }
}

#[cfg(test)]
mod tests;
