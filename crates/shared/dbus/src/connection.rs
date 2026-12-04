use crate::{
    Message, Value, address, invalid,
    message::{FIXED_HEADER_SIZE, frame},
};

use std::{
    collections::VecDeque,
    io::{self, Read, Result, Write},
    os::{
        fd::{AsFd, BorrowedFd},
        unix::{fs::MetadataExt, net::UnixStream},
    },
};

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Authentication {
    Writing,
    AwaitingReply,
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
    output: VecDeque<Vec<u8>>,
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
        let address = std::env::var(SESSION_BUS_VARIABLE).map_err(io::Error::other)?;
        Self::connect(&address)
    }

    pub fn system() -> Result<Self> {
        let address = std::env::var(SYSTEM_BUS_VARIABLE)
            .unwrap_or_else(|_| DEFAULT_SYSTEM_BUS_ADDRESS.into());
        Self::connect(&address)
    }

    /// Connect, queue `AUTH EXTERNAL` with the process uid, and queue Hello.
    pub fn connect(address: &str) -> Result<Self> {
        let socket = address::connect(address)?;
        socket.set_nonblocking(true)?;

        let uid = std::fs::metadata("/proc/self")?.uid().to_string();
        let hex_uid: String = uid.bytes().map(|byte| format!("{byte:02x}")).collect();
        let auth_request = format!("\0AUTH EXTERNAL {hex_uid}\r\n").into_bytes();

        let mut connection = Self {
            socket,
            authentication: Authentication::Writing,
            input: Vec::new(),
            output: VecDeque::from([auth_request]),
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
        self.output.push_back(message.encode()?);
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

    /// Output is pending and not blocked waiting for the SASL reply.
    pub fn wants_write(&self) -> bool {
        !self.output.is_empty() && self.authentication != Authentication::AwaitingReply
    }

    /// Call on writable readiness while wants_write() is true.
    pub fn flush(&mut self) -> Result<()> {
        while self.wants_write() {
            let front = self.output.front().unwrap();

            match self.socket.write(&front[self.offset..]) {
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

        let front_length = self.output.front().map_or(0, Vec::len);

        if self.offset != front_length {
            return;
        }

        self.output.pop_front();

        if self.authentication == Authentication::Writing {
            self.authentication = Authentication::AwaitingReply;
        }

        self.offset = 0
    }

    /// Parse buffered input: first the SASL reply, then complete messages.
    fn consume(&mut self, messages: &mut Vec<Message>) -> Result<()> {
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

            messages.push(Message::decode(&bytes[..message_size])?);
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

        if self.authentication != Authentication::AwaitingReply || !line.starts_with(SASL_OK_PREFIX)
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "D-Bus EXTERNAL rejected",
            ));
        }

        let guid = &line[SASL_OK_PREFIX.len()..];

        if guid.len() != SERVER_GUID_LENGTH || !guid.iter().all(u8::is_ascii_hexdigit) {
            return Err(invalid());
        }

        self.input.drain(..line_end + SASL_LINE_END.len());
        self.authentication = Authentication::Complete;
        self.output.push_front(SASL_BEGIN.to_vec());
        self.flush()?;

        Ok(true)
    }

    /// Drain readable frames. Discard the connection after an error.
    pub fn poll_read(&mut self) -> Result<Vec<Message>> {
        let mut messages = Vec::new();
        let mut chunk = [0; READ_CHUNK_SIZE];

        loop {
            match self.socket.read(&mut chunk) {
                Ok(0) if !messages.is_empty() && self.input.is_empty() => break,
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(received) => {
                    self.input.extend_from_slice(&chunk[..received]);
                    self.consume(&mut messages)?
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }

        Ok(messages)
    }
}
