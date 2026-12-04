use crate::{Message, Value, address, invalid, message::frame};
use std::{
    collections::VecDeque,
    io::{self, Read, Result, Write},
    os::{
        fd::{AsFd, BorrowedFd},
        unix::{fs::MetadataExt, net::UnixStream},
    },
};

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
    input: Vec<u8>,
    output: VecDeque<Vec<u8>>,
    offset: usize,
    next_serial: u32,
}

impl AsFd for Connection {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }
}

impl Connection {
    pub fn session() -> Result<Self> {
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").map_err(io::Error::other)?;
        Self::connect(&address)
    }

    pub fn system() -> Result<Self> {
        Self::connect(
            &std::env::var("DBUS_SYSTEM_BUS_ADDRESS")
                .unwrap_or_else(|_| "unix:path=/run/dbus/system_bus_socket".into()),
        )
    }

    pub fn connect(address: &str) -> Result<Self> {
        let socket = address::connect(address)?;
        socket.set_nonblocking(true)?;
        let uid = std::fs::metadata("/proc/self")?.uid().to_string();
        let hex: String = uid.bytes().map(|b| format!("{b:02x}")).collect();
        let mut connection = Self {
            socket,
            authentication: Authentication::Writing,
            input: Vec::new(),
            output: VecDeque::from([format!("\0AUTH EXTERNAL {hex}\r\n").into_bytes()]),
            offset: 0,
            next_serial: 1,
        };
        connection.send(Message::bus("Hello", vec![]))?;
        Ok(connection)
    }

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

    pub fn wants_write(&self) -> bool {
        !self.output.is_empty() && self.authentication != Authentication::AwaitingReply
    }

    /// Call on writable readiness while wants_write() is true.
    pub fn flush(&mut self) -> Result<()> {
        while self.wants_write() {
            let front = self.output.front().unwrap();
            match self.socket.write(&front[self.offset..]) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => {
                    self.offset += n;
                    if self.offset == front.len() {
                        self.output.pop_front();
                        if self.authentication == Authentication::Writing {
                            self.authentication = Authentication::AwaitingReply;
                        }
                        self.offset = 0
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn consume(&mut self, messages: &mut Vec<Message>) -> Result<()> {
        if self.authentication != Authentication::Complete {
            let Some(end) = self.input.windows(2).position(|w| w == b"\r\n") else {
                if self.input.len() > 8192 {
                    return Err(invalid());
                }
                return Ok(());
            };
            if self.authentication != Authentication::AwaitingReply
                || !self.input[..end].starts_with(b"OK ")
            {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "D-Bus EXTERNAL rejected",
                ));
            }
            let guid = &self.input[3..end];
            if guid.len() != 32 || !guid.iter().all(u8::is_ascii_hexdigit) {
                return Err(invalid());
            }
            self.input.drain(..end + 2);
            self.authentication = Authentication::Complete;
            self.output.push_front(b"BEGIN\r\n".to_vec());
            self.flush()?
        }
        let mut consumed = 0;
        while self.input.len() - consumed >= 16 {
            let bytes = &self.input[consumed..];
            let (_, size) = frame(bytes)?;
            if bytes.len() < size {
                break;
            }
            messages.push(Message::decode(&bytes[..size])?);
            consumed += size
        }
        self.input.drain(..consumed);
        Ok(())
    }

    /// Drain readable frames. Discard the connection after an error.
    pub fn poll_read(&mut self) -> Result<Vec<Message>> {
        let mut messages = Vec::new();
        let mut chunk = [0; 8192];
        loop {
            match self.socket.read(&mut chunk) {
                Ok(0) if !messages.is_empty() && self.input.is_empty() => break,
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => {
                    self.input.extend_from_slice(&chunk[..n]);
                    self.consume(&mut messages)?
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(messages)
    }
}
