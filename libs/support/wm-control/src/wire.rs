//! The `journey-wm` control socket: one request, one reply, in order, on a Unix stream.
//!
//! A message is a little-endian `u32` length and that many payload bytes; descriptors
//! (the wakeup epoll, client sockets) travel with a reply's first byte. A request payload
//! is a [`Request`]; its reply is the value the matching fixture call returns, in the
//! [`Wire`] encoding below. Both ends are built from one checkout, so there is no version.

mod records;
mod values;

use values::invalid;
pub use values::{Reader, Wire, Writer};

use crate::{Input, LockRecovery, Options};
use std::{
    io::{self, Read, Write},
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
};

/// Upper bound of one message: a few 8K HDR frames.
const MAX_MESSAGE: usize = 1 << 30;

/// One call on the compositor fixture.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Boots the fixture; the reply carries the wakeup descriptor and the frame file.
    Boot(Options),
    Windows,
    Focused,
    Workspace,
    Animation,
    Input(Input),
    /// Captures a frame into the frame file; the reply is its `(width, height)`.
    Frame,
    /// Virtual nanoseconds to skip.
    Advance(u64),
    Layers,
    /// The reply carries the client's socket.
    ConnectExternal,
    /// The reply carries the portal's socket.
    ConnectPortal,
    SignalsHdr,
    /// Captures the output's codes into the frame file; the reply is
    /// `((width, height), maxval)`.
    Codes,
    Ctl(String),
    ReloadConfig,
    SetLockRecovery(LockRecovery),
    StartProfile,
    StopProfile,
    /// An in-fixture test client; the reply is its index.
    AddClient,
    /// `(client, app_id, color)`: a flat-colour toplevel; the reply is its surface id.
    CreateWindow(u64, String, u32),
    Vulkan,
    GpuFallback,
    ComposedOnGpu,
    LoseDeviceOnNextSubmit,
    DeviceLossPending,
    LoginReveal(bool),
}

impl Wire for Request {
    fn put(&self, out: &mut Writer) {
        let tag = |out: &mut Writer, tag: u8| out.u8(tag);

        match self {
            Self::Boot(options) => {
                tag(out, 0);
                options.put(out);
            }
            Self::Windows => tag(out, 1),
            Self::Focused => tag(out, 2),
            Self::Workspace => tag(out, 3),
            Self::Animation => tag(out, 4),
            Self::Input(input) => {
                tag(out, 5);
                input.put(out);
            }
            Self::Frame => tag(out, 6),
            Self::Advance(ns) => {
                tag(out, 7);
                ns.put(out);
            }
            Self::Layers => tag(out, 8),
            Self::ConnectExternal => tag(out, 9),
            Self::ConnectPortal => tag(out, 10),
            Self::SignalsHdr => tag(out, 11),
            Self::Codes => tag(out, 12),
            Self::Ctl(line) => {
                tag(out, 13);
                line.put(out);
            }
            Self::ReloadConfig => tag(out, 14),
            Self::SetLockRecovery(recovery) => {
                tag(out, 15);
                recovery.put(out);
            }
            Self::StartProfile => tag(out, 16),
            Self::StopProfile => tag(out, 17),
            Self::AddClient => tag(out, 18),
            Self::CreateWindow(client, app_id, color) => {
                tag(out, 19);
                client.put(out);
                app_id.put(out);
                color.put(out);
            }
            Self::Vulkan => tag(out, 20),
            Self::GpuFallback => tag(out, 21),
            Self::ComposedOnGpu => tag(out, 22),
            Self::LoseDeviceOnNextSubmit => tag(out, 23),
            Self::DeviceLossPending => tag(out, 24),
            Self::LoginReveal(content) => {
                tag(out, 25);
                content.put(out);
            }
        }
    }

    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        Ok(match input.u8()? {
            0 => Self::Boot(Wire::get(input)?),
            1 => Self::Windows,
            2 => Self::Focused,
            3 => Self::Workspace,
            4 => Self::Animation,
            5 => Self::Input(Wire::get(input)?),
            6 => Self::Frame,
            7 => Self::Advance(Wire::get(input)?),
            8 => Self::Layers,
            9 => Self::ConnectExternal,
            10 => Self::ConnectPortal,
            11 => Self::SignalsHdr,
            12 => Self::Codes,
            13 => Self::Ctl(Wire::get(input)?),
            14 => Self::ReloadConfig,
            15 => Self::SetLockRecovery(Wire::get(input)?),
            16 => Self::StartProfile,
            17 => Self::StopProfile,
            18 => Self::AddClient,
            19 => Self::CreateWindow(Wire::get(input)?, Wire::get(input)?, Wire::get(input)?),
            20 => Self::Vulkan,
            21 => Self::GpuFallback,
            22 => Self::ComposedOnGpu,
            23 => Self::LoseDeviceOnNextSubmit,
            24 => Self::DeviceLossPending,
            25 => Self::LoginReveal(Wire::get(input)?),
            tag => return Err(invalid(&format!("request tag {tag}"))),
        })
    }
}

/// Sends `value` as one message with `fds` attached.
pub fn send(stream: &UnixStream, value: &impl Wire, fds: &[BorrowedFd<'_>]) -> io::Result<()> {
    let mut out = Writer::default();
    out.u32(0);
    value.put(&mut out);
    let mut bytes = out.into_bytes();
    let length = u32::try_from(bytes.len() - 4).map_err(io::Error::other)?;
    bytes[..4].copy_from_slice(&length.to_le_bytes());

    let sent = if fds.is_empty() {
        0
    } else {
        stilra_sys::ancillary::send(stream.as_fd(), &bytes, fds)?
    };

    let mut writer = stream;
    writer.write_all(&bytes[sent..])
}

/// Receives one message, pushing attached descriptors onto `fds`. `None` at end of stream
/// before a message starts.
pub fn receive(stream: &UnixStream, fds: &mut Vec<OwnedFd>) -> io::Result<Option<Vec<u8>>> {
    let mut header = [0; 4];
    let mut have = 0;

    while have < header.len() {
        let received = stilra_sys::ancillary::recv(stream.as_fd(), &mut header[have..], fds)?;

        if received.bytes == 0 {
            return if have == 0 {
                Ok(None)
            } else {
                Err(io::ErrorKind::UnexpectedEof.into())
            };
        }

        have += received.bytes;
    }

    let length = u32::from_le_bytes(header) as usize;

    if length > MAX_MESSAGE {
        return Err(invalid(&format!("message of {length} bytes")));
    }

    let mut payload = vec![0; length];
    let mut reader = stream;
    reader.read_exact(&mut payload)?;

    Ok(Some(payload))
}

/// Decodes a whole payload as one `T`.
pub fn decode<T: Wire>(payload: &[u8]) -> io::Result<T> {
    let mut input = Reader::new(payload);
    let value = T::get(&mut input)?;
    input.finish()?;

    Ok(value)
}

#[cfg(test)]
mod tests;
