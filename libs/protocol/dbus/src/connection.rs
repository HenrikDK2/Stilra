mod output;
mod pending;
use crate::{
    Message, address, invalid,
    message::{FIXED_HEADER_SIZE, frame},
};
use output::Outgoing;
use pending::Pending;

use std::{
    collections::VecDeque,
    io::{self, Read, Result},
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::{fs::MetadataExt, net::UnixStream},
    },
};

use crate::sensitive;
use stilra_sys::{ancillary, secret::erase};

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
const MAX_POLL_MESSAGES: usize = 1024;
const MAX_POLL_BYTES: usize = 4 * 1024 * 1024;

/// The Hello call is always the first message, so it carries this serial.
const FIRST_SERIAL: u32 = 1;

#[cfg(test)]
mod tests;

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

/// Socket connect is synchronous. Authentication and Hello advance on readiness.
/// Match the Hello reply (serial 1) to obtain the unique bus name.
pub struct Connection {
    socket: UnixStream,
    authentication: Authentication,
    /// Received bytes not yet parsed into SASL lines or messages.
    input: Vec<u8>,
    /// Encoded messages waiting to be written, oldest first.
    output: VecDeque<Outgoing>,
    sensitive: bool,
    negotiate_fds: bool,
    fd_enabled: bool,
    /// Messages dropped for failing to decode; logged at powers of two.
    undecodable: u32,
    input_fds: Vec<OwnedFd>,
    /// Bytes of `output.front()` already written.
    offset: usize,
    /// Serial for the next sent message. Never zero; wraps from `u32::MAX` to 1.
    next_serial: u32,
    /// Destinations of calls awaiting replies.
    pending: Pending,
}

impl Drop for Connection {
    fn drop(&mut self) {
        if self.sensitive {
            erase(&mut self.input);
        }
    }
}

impl AsFd for Connection {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }
}

impl Connection {
    /// Erase inbound wire storage, outbound bodies and queued frames. Enable
    /// before sending credentials. Call [Message::erase_body] on decoded replies.
    pub fn protect_credentials(&mut self) {
        self.sensitive = true;
    }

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
        use std::fmt::Write as _;

        let socket = address::connect(address)?;
        socket.set_nonblocking(true)?;

        let uid = std::fs::metadata("/proc/self")?.uid().to_string();
        let mut auth_request = String::from("\0AUTH EXTERNAL ");

        for byte in uid.bytes() {
            let _ = write!(auth_request, "{byte:02x}");
        }

        auth_request.push_str("\r\n");
        let auth_request = auth_request.into_bytes();

        let mut connection = Self {
            socket,
            authentication: Authentication::Writing,
            input: Vec::new(),
            output: VecDeque::from([auth_request.into()]),
            sensitive: false,
            negotiate_fds,
            fd_enabled: false,
            undecodable: 0,
            input_fds: Vec::new(),
            offset: 0,
            next_serial: FIRST_SERIAL,
            pending: Pending::default(),
        };

        connection.send(Message::bus("Hello", vec![]))?;

        Ok(connection)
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

            // Framing held, so the stream stays in sync: drop a message that
            // fails to decode (its descriptors close with it) and keep going.
            match Message::decode_with_fds(
                &bytes[..message_size],
                std::mem::take(&mut self.input_fds),
                packed_bytes,
            ) {
                Ok(mut message) => {
                    if self.pending.accept(&mut message) {
                        messages.push(message);
                    }
                }
                Err(error) => {
                    self.undecodable += 1;

                    if self.undecodable.is_power_of_two() {
                        stilra_log::warn!(
                            "dbus",
                            "dropped undecodable {message_size}-byte message ({error}); {} so far",
                            self.undecodable
                        );
                    }
                }
            }
            consumed += message_size
        }

        if self.sensitive {
            sensitive::discard(&mut self.input, consumed);
        } else {
            self.input.drain(..consumed);
        }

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
        if let Err(error) = self.read_available(packed_bytes, &mut messages) {
            if self.sensitive {
                messages.iter_mut().for_each(Message::erase_body);
            }
            return Err(error);
        }
        Ok(messages)
    }

    #[cfg(test)]
    pub(crate) fn for_test(socket: UnixStream) -> Self {
        Self {
            socket,
            authentication: Authentication::Complete,
            input: Vec::new(),
            output: VecDeque::new(),
            sensitive: false,
            negotiate_fds: false,
            fd_enabled: false,
            undecodable: 0,
            input_fds: Vec::new(),
            offset: 0,
            next_serial: FIRST_SERIAL,
            pending: Pending::default(),
        }
    }

    fn read_available(&mut self, packed_bytes: bool, messages: &mut Vec<Message>) -> Result<()> {
        let mut chunk = [0; READ_CHUNK_SIZE];
        let mut read_bytes = 0usize;

        while messages.len() < MAX_POLL_MESSAGES && read_bytes < MAX_POLL_BYTES {
            match self.read_chunk(&mut chunk) {
                Ok(0) if !messages.is_empty() && self.input.is_empty() => break,
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(received) => {
                    read_bytes = read_bytes.saturating_add(received);
                    if self.sensitive {
                        sensitive::append(&mut self.input, &chunk[..received]);
                        erase(&mut chunk[..received]);
                    } else {
                        self.input.extend_from_slice(&chunk[..received]);
                    }
                    self.consume(messages, packed_bytes)?
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }

        Ok(())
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
