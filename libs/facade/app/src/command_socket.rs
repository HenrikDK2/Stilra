use crate::{EventService, Interest};
use std::{
    io::{self, Read},
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::{UnixListener, UnixStream},
    },
};

use stilra_sys::event::Timer;

const LISTENER: u32 = 0;
const DEADLINE: u32 = 1;
pub(super) const MAX_BYTES: usize = 65536;
const READ_TIMEOUT_NS: u64 = 200_000_000;

/// Reads one UTF-8 command per connection, in accept order.
///
/// ```ignore
/// runtime.attach(CommandSocket::new(listener)?, |model, line| model.command(line))?;
/// ```
pub struct CommandSocket {
    pub(super) path: Option<std::path::PathBuf>,
    listener: UnixListener,
    deadline: Timer,
    peer: Option<UnixStream>,
    generation: u32,
    buffer: Vec<u8>,
}

impl CommandSocket {
    /// Decode complete lines in arrival order, ignoring unrecognized commands.
    pub fn commands<'a, M: 'static, C: std::str::FromStr>(
        self,
        runtime: &mut crate::Runtime<'a, M>,
        mut receive: impl FnMut(&mut M, C) -> io::Result<()> + 'a,
    ) -> io::Result<()> {
        runtime.attach(self, move |model, line| {
            if let Ok(command) = line.parse() {
                receive(model, command)?;
            }

            Ok(())
        })?;
        Ok(())
    }

    pub fn new(listener: UnixListener) -> io::Result<Self> {
        listener.set_nonblocking(true)?;
        Ok(Self {
            path: None,
            listener,
            deadline: Timer::new()?,
            peer: None,
            generation: DEADLINE,
            buffer: Vec::new(),
        })
    }

    fn finish(&mut self) -> io::Result<()> {
        self.deadline.set(0)?;
        self.peer = None;
        self.buffer.clear();

        Ok(())
    }
}

impl Drop for CommandSocket {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl EventService for CommandSocket {
    type Event = String;

    fn interests(&self, visit: &mut dyn FnMut(u32, BorrowedFd<'_>, Interest)) {
        if let Some(peer) = &self.peer {
            visit(self.generation, peer.as_fd(), Interest::READ);
            visit(DEADLINE, self.deadline.as_fd(), Interest::READ);
        } else {
            visit(LISTENER, self.listener.as_fd(), Interest::READ);
        }
    }

    fn ready(&mut self, key: u32) -> io::Result<Option<String>> {
        if key == LISTENER && self.peer.is_none() {
            match self.listener.accept() {
                Ok((peer, _)) => {
                    peer.set_nonblocking(true)?;
                    self.deadline.set(READ_TIMEOUT_NS)?;
                    self.generation = self.generation.wrapping_add(1).max(DEADLINE + 1);
                    self.peer = Some(peer);
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error),
            }
        } else if key == DEADLINE && self.peer.is_some() {
            match self.deadline.consume() {
                Ok(()) => self.finish()?,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error),
            }
        } else if key == self.generation
            && let Some(peer) = &mut self.peer
        {
            let mut chunk = [0; 4096];

            loop {
                match peer.read(&mut chunk) {
                    Ok(0) => {
                        let command = std::str::from_utf8(&self.buffer).ok().map(str::to_owned);
                        self.finish()?;
                        return Ok(command);
                    }
                    Ok(count) if self.buffer.len() + count <= MAX_BYTES => {
                        self.buffer.extend_from_slice(&chunk[..count]);
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    _ => {
                        self.finish()?;
                        break;
                    }
                }
            }
        }

        Ok(None)
    }
}
