use crate::{
    Message, Value, address, invalid,
    message::{FIXED_HEADER_SIZE, frame},
};

use std::{
    collections::VecDeque,
    io::{self, Read, Result, Write},
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::{fs::MetadataExt, net::UnixStream},
    },
    sync::Arc,
};

use stilra_sys::ancillary;

const SESSION_BUS_VARIABLE: &str = "DBUS_SESSION_BUS_ADDRESS";
const SYSTEM_BUS_VARIABLE: &str = "DBUS_SYSTEM_BUS_ADDRESS";
const DEFAULT_SYSTEM_BUS_ADDRESS: &str = "unix:path=/run/dbus/system_bus_socket";

/// Line terminator of the SASL authentication protocol.
const SASL_LINE_END: &[u8] = b"\r\n";
const SASL_OK_PREFIX: &[u8] = b"OK ";
const SASL_BEGIN: &[u8] = b"BEGIN\r\n";

/// Length of the hex-encoded server GUID in the SASL `OK` reply.
const SERVER_GUID_LENGTH: usize = 32;

/// Longest SASL line accepted before the reply counts as malformed.
const MAX_SASL_LINE: usize = 8192;

const READ_CHUNK_SIZE: usize = 8192;

/// The Hello call is always the first message, so it carries this serial.
const FIRST_SERIAL: u32 = 1;

pub(crate) fn session_address() -> Result<String> {
    std::env::var(SESSION_BUS_VARIABLE).map_err(io::Error::other)
}

pub(crate) fn system_address() -> String {
    std::env::var(SYSTEM_BUS_VARIABLE).unwrap_or_else(|_| DEFAULT_SYSTEM_BUS_ADDRESS.into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Authentication {
    Writing,
    AwaitingReply,
    WritingNegotiation,
    AwaitingNegotiation,
    Complete,
}

struct Outgoing {
    bytes: Vec<u8>,
    fds: Vec<Arc<OwnedFd>>,
}

impl From<Vec<u8>> for Outgoing {
    fn from(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            fds: Vec::new(),
        }
    }
}

/// Socket connect is synchronous. Authentication and Hello advance on readiness.
/// Match the Hello reply (serial 1) to obtain the unique bus name.
pub struct Connection {
    socket: UnixStream,
    authentication: Authentication,
    /// Received bytes not yet parsed into SASL lines or messages.
    input: Vec<u8>,
    /// Encoded messages waiting to be written, oldest first.
    output: VecDeque<Outgoing>,
    negotiate_fds: bool,
    fd_enabled: bool,
    input_fds: Vec<OwnedFd>,
    /// Bytes of `output.front()` already written.
    offset: usize,
    /// Serial for the next sent message. Never zero; wraps from `u32::MAX` to 1.
    next_serial: u32,
}

impl AsFd for Connection {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }
}

impl Connection {
    pub fn session() -> Result<Self> {
        Self::connect(&session_address()?)
    }

    /// Connect to the activating bus, or to the session bus on a manual launch.
    ///
    /// ```no_run
    /// let connection = stilra_dbus::Connection::session_activation()?;
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn session_activation() -> Result<Self> {
        match std::env::var("DBUS_STARTER_ADDRESS") {
            Ok(address) => Self::connect(&address),
            Err(std::env::VarError::NotPresent) => Self::session(),
            Err(error) => Err(io::Error::other(error)),
        }
    }

    pub fn system() -> Result<Self> {
        Self::open_system(false)
    }

    /// Connect to the system bus and negotiate Unix descriptor passing.
    pub fn system_with_fds() -> Result<Self> {
        Self::open_system(true)
    }

    fn open_system(negotiate_fds: bool) -> Result<Self> {
        Self::open(&system_address(), negotiate_fds)
    }

    /// Connect, queue `AUTH EXTERNAL` with the process uid, and queue Hello.
    pub fn connect(address: &str) -> Result<Self> {
        Self::open(address, false)
    }

    /// Connect to a Unix bus and negotiate Unix descriptor passing.
    pub fn connect_with_fds(address: &str) -> Result<Self> {
        Self::open(address, true)
    }

    fn open(address: &str, negotiate_fds: bool) -> Result<Self> {
        let socket = address::connect(address)?;
        socket.set_nonblocking(true)?;

        let uid = std::fs::metadata("/proc/self")?.uid().to_string();
        let hex_uid: String = uid.bytes().map(|byte| format!("{byte:02x}")).collect();
        let auth_request = format!("\0AUTH EXTERNAL {hex_uid}\r\n").into_bytes();

        let mut connection = Self {
            socket,
            authentication: Authentication::Writing,
            input: Vec::new(),
            output: VecDeque::from([auth_request.into()]),
            negotiate_fds,
            fd_enabled: false,
            input_fds: Vec::new(),
            offset: 0,
            next_serial: FIRST_SERIAL,
        };

        connection.send(Message::bus("Hello", vec![]))?;

        Ok(connection)
    }

    /// Assign the next serial, queue the message, and try to flush.
    pub fn send(&mut self, mut message: Message) -> Result<u32> {
        let serial = self.next_serial;
        message.serial = serial;

        if message.fds.len() > ancillary::MAX_FDS || !message.fds.is_empty() && !self.negotiate_fds
        {
            return Err(invalid());
        }

        self.output.push_back(Outgoing {
            bytes: message.encode()?,
            fds: message.fds,
        });
        self.next_serial = serial.wrapping_add(1).max(1);
        self.flush()?;

        Ok(serial)
    }

    pub fn request_name(&mut self, name: &str, flags: u32) -> Result<u32> {
        self.send(Message::bus(
            "RequestName",
            vec![Value::String(name.into()), Value::U32(flags)],
        ))
    }

    pub fn add_match(&mut self, rule: &str) -> Result<u32> {
        self.send(Message::bus("AddMatch", vec![Value::String(rule.into())]))
    }

    pub fn remove_match(&mut self, rule: &str) -> Result<u32> {
        self.send(Message::bus(
            "RemoveMatch",
            vec![Value::String(rule.into())],
        ))
    }

    /// Output is pending and not blocked waiting for the SASL reply.
    pub fn wants_write(&self) -> bool {
        !self.output.is_empty()
            && !matches!(
                self.authentication,
                Authentication::AwaitingReply | Authentication::AwaitingNegotiation
            )
    }

    /// Call on writable readiness while wants_write() is true.
    pub fn flush(&mut self) -> Result<()> {
        while self.wants_write() {
            let front = self.output.front().unwrap();

            let bytes = &front.bytes[self.offset..];

            let written = if front.fds.is_empty() || self.offset != 0 {
                self.socket.write(bytes)
            } else if self.fd_enabled {
                let fds: Vec<_> = front.fds.iter().map(|fd| fd.as_fd()).collect();
                ancillary::send(&self.socket, bytes, &fds)
            } else {
                return Err(io::Error::other("D-Bus Unix FD negotiation rejected"));
            };

            match written {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(written) => self.advance_output(written),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }

        Ok(())
    }

    /// Record `written` bytes of the front buffer and drop it once complete.
    fn advance_output(&mut self, written: usize) {
        self.offset += written;

        let front_length = self.output.front().map_or(0, |front| front.bytes.len());

        if self.offset != front_length {
            return;
        }

        self.output.pop_front();

        self.authentication = match self.authentication {
            Authentication::Writing => Authentication::AwaitingReply,
            Authentication::WritingNegotiation => Authentication::AwaitingNegotiation,
            state => state,
        };

        self.offset = 0
    }

    /// Parse buffered input: first the SASL reply, then complete messages.
    fn consume(&mut self, messages: &mut Vec<Message>, packed_bytes: bool) -> Result<()> {
        if self.authentication != Authentication::Complete && !self.consume_auth_reply()? {
            return Ok(());
        }

        let mut consumed = 0;

        while self.input.len() - consumed >= FIXED_HEADER_SIZE {
            let bytes = &self.input[consumed..];
            let message_size = frame(bytes)?.total_size;

            if bytes.len() < message_size {
                break;
            }

            messages.push(Message::decode_with_fds(
                &bytes[..message_size],
                std::mem::take(&mut self.input_fds),
                packed_bytes,
            )?);
            consumed += message_size
        }

        self.input.drain(..consumed);

        Ok(())
    }

    /// Handle the SASL reply line once it has fully arrived. Returns `false`
    /// while the line is still incomplete.
    fn consume_auth_reply(&mut self) -> Result<bool> {
        let Some(line_end) = self
            .input
            .windows(SASL_LINE_END.len())
            .position(|window| window == SASL_LINE_END)
        else {
            if self.input.len() > MAX_SASL_LINE {
                return Err(invalid());
            }

            return Ok(false);
        };

        let line = &self.input[..line_end];

        let command = match self.authentication {
            Authentication::AwaitingReply if valid_guid(line) && self.negotiate_fds => {
                self.authentication = Authentication::WritingNegotiation;
                b"NEGOTIATE_UNIX_FD\r\n".as_slice()
            }
            Authentication::AwaitingReply if valid_guid(line) => SASL_BEGIN,
            Authentication::AwaitingNegotiation if line == b"AGREE_UNIX_FD" => {
                self.fd_enabled = true;
                SASL_BEGIN
            }
            Authentication::AwaitingNegotiation
                if line == b"ERROR" || line.starts_with(b"ERROR ") =>
            {
                SASL_BEGIN
            }

            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "D-Bus authentication rejected",
                ));
            }
        };

        self.input.drain(..line_end + SASL_LINE_END.len());
        let complete = command == SASL_BEGIN;

        if complete {
            self.authentication = Authentication::Complete;
        }

        self.output.push_front(command.to_vec().into());
        self.flush()?;

        Ok(complete)
    }

    /// Drain readable frames. Discard the connection after an error.
    pub fn poll_read(&mut self) -> Result<Vec<Message>> {
        self.read_messages(false)
    }

    /// Like [Self::poll_read], returning [Value::Bytes] for body byte arrays.
    pub fn poll_read_packed(&mut self) -> Result<Vec<Message>> {
        self.read_messages(true)
    }

    fn read_messages(&mut self, packed_bytes: bool) -> Result<Vec<Message>> {
        let mut messages = Vec::new();
        let mut chunk = [0; READ_CHUNK_SIZE];

        loop {
            match self.read_chunk(&mut chunk) {
                Ok(0) if !messages.is_empty() && self.input.is_empty() => break,
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(received) => {
                    self.input.extend_from_slice(&chunk[..received]);
                    self.consume(&mut messages, packed_bytes)?
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }

        Ok(messages)
    }

    fn read_chunk(&mut self, chunk: &mut [u8]) -> Result<usize> {
        if !self.fd_enabled {
            return self.socket.read(chunk);
        }

        // Never read across a frame boundary: rights belong to one message.
        let target = if self.input.len() < FIXED_HEADER_SIZE {
            FIXED_HEADER_SIZE
        } else {
            frame(&self.input)?.total_size
        };
        let limit = (target - self.input.len()).min(chunk.len());
        let received = ancillary::recv(&self.socket, &mut chunk[..limit], &mut self.input_fds)?;

        if received.fds_truncated
            || received.data_truncated
            || self.input_fds.len() > ancillary::MAX_FDS
        {
            return Err(invalid());
        }

        Ok(received.bytes)
    }
}

fn valid_guid(line: &[u8]) -> bool {
    line.strip_prefix(SASL_OK_PREFIX).is_some_and(|guid| {
        guid.len() == SERVER_GUID_LENGTH && guid.iter().all(u8::is_ascii_hexdigit)
    })
}
