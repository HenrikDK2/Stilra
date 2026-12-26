use crate::{EventService, Interest};
use std::{
    io::{self, Read},
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::{UnixListener, UnixStream},
    },
};

use stilra_os_api::private_socket::Capped;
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
    buffer: Capped,
}

impl CommandSocket {
    /// Decode complete lines in arrival order, ignoring unrecognized commands.
    pub fn commands<'a, M: 'static, C: std::str::FromStr>(
        self,
        runtime: &mut crate::Runtime<'a, M>,
        mut receive: impl FnMut(&mut M, C) -> io::Result<()> + 'a,
    ) -> io::Result<crate::ServiceHandle<Self>> {
        runtime.attach(self, move |model, line| {
            if let Ok(command) = line.parse() {
                receive(model, command)?;
            }

            Ok(())
        })
    }

    // Claimants connect and finish writing while holding the same lock.
    // Never wait on it here: a full backlog may itself need dispatch.
    #[cfg(feature = "ui")]
    pub fn retire_if_idle(&mut self) -> io::Result<std::ops::ControlFlow<(), Option<u64>>> {
        use std::{fs::TryLockError, ops::ControlFlow};
        if self.peer.is_some() {
            return Ok(ControlFlow::Continue(None));
        }
        let Some(path) = self.path.as_ref() else {
            return Ok(ControlFlow::Break(()));
        };
        let guard = Self::guard(path)?;
        match guard.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Ok(ControlFlow::Continue(Some(
                    stilra_sys::time::monotonic_ns().saturating_add(5_000_000),
                )));
            }
            Err(TryLockError::Error(error)) => return Err(error),
        }
        if stilra_sys::event::wait_readable(self.listener.as_fd(), std::time::Duration::ZERO)? {
            return Ok(ControlFlow::Continue(None));
        }
        std::fs::remove_file(path)?;
        self.path = None;
        Ok(ControlFlow::Break(()))
    }

    pub fn new(listener: UnixListener) -> io::Result<Self> {
        listener.set_nonblocking(true)?;
        Ok(Self {
            path: None,
            listener,
            deadline: Timer::new()?,
            peer: None,
            generation: DEADLINE,
            buffer: Capped::default(),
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

    fn ready(&mut self, mut key: u32) -> io::Result<Option<String>> {
        if key == LISTENER && self.peer.is_none() {
            match stilra_os_api::private_socket::accept_owner(&self.listener) {
                Ok(Some(peer)) => {
                    peer.set_nonblocking(true)?;
                    self.deadline.set(READ_TIMEOUT_NS)?;
                    self.generation = self.generation.wrapping_add(1).max(DEADLINE + 1);
                    self.peer = Some(peer);
                    key = self.generation;
                }
                Ok(None) => {}
                Err(error) => return Err(error),
            }
        }
        if key == DEADLINE && self.peer.is_some() {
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
                        let command = self.buffer.text();
                        self.finish()?;
                        return Ok(command);
                    }
                    Ok(count) if self.buffer.push(&chunk[..count], MAX_BYTES) => {}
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

#[cfg(all(test, feature = "ui"))]
mod tests;
