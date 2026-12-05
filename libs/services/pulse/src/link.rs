use super::{Audio, AudioCommand, Client};
use std::{
    os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd},
    path::{Path, PathBuf},
};

use stilra_sys::inotify::Watch;

/// Notification from an explicitly connected Pulse client.
#[derive(Debug)]
pub enum AudioEvent {
    Changed,
    Disconnected(std::io::Error),
}

/// Opens one Pulse connection on demand. A later command can reconnect after disconnect.
pub struct LazyClient {
    path: PathBuf,
    generation: u32,
    client: Option<Client>,
}

impl LazyClient {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            generation: 0,
            client: None,
        }
    }

    /// Reuse the active client or open a socket for this command.
    pub fn connect(&mut self) -> std::io::Result<&mut Client> {
        if self.client.is_none() {
            self.client = Some(Client::connect(&self.path)?);
            self.generation = self.generation.wrapping_add(1);
        }

        Ok(self.client.as_mut().expect("connected above"))
    }

    pub fn client(&self) -> Option<&Client> {
        self.client.as_ref()
    }

    pub fn generation(&self) -> u32 {
        self.generation
    }

    pub fn dispatch(&mut self, generation: u32) -> Option<AudioEvent> {
        if generation != self.generation {
            return None;
        }

        match self.client.as_mut()?.dispatch() {
            Ok(changed) => changed.then_some(AudioEvent::Changed),
            Err(error) => {
                self.client = None;
                Some(AudioEvent::Disconnected(error))
            }
        }
    }
}

/// Pulse connection that survives server restarts.
///
/// A directory watch on the socket path is armed before the first connect, so a socket
/// created between a hangup and the reconnect attempt is never missed. While down, the
/// watch is the only descriptor that can wake the panel: no timers, no retries.
pub struct Link {
    path: PathBuf,
    watch: Option<Watch>,
    generation: u32,
    pub client: Option<Client>,
}

impl Link {
    pub fn new(path: &Path) -> Self {
        let watch = Watch::new(path).ok();
        let client = Client::connect(path).ok();

        Self {
            path: path.to_owned(),
            watch,
            generation: 1,
            client,
        }
    }

    pub fn current(&self) -> Option<&Audio> {
        self.client.as_ref().map(|client| &client.snapshot)
    }

    pub fn command(&mut self, command: AudioCommand<'_>) -> std::io::Result<()> {
        self.client
            .as_mut()
            .ok_or(std::io::ErrorKind::NotConnected)?
            .command(command)
    }

    /// Client socket first, then the watch.
    pub fn fds(&self) -> impl Iterator<Item = (BorrowedFd<'_>, bool)> {
        let client = self
            .client
            .iter()
            .map(|client| (client.fd(), client.wants_write()));
        let watch = self.watch.iter().map(|watch| (watch.as_fd(), false));

        client.chain(watch)
    }

    /// Stable source key for the current client. Zero is reserved for the watch.
    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// Handles a ready descriptor. Returns whether the audio snapshot changed.
    pub fn dispatch(&mut self, fd: RawFd) -> bool {
        if let Some(client) = &mut self.client
            && client.fd().as_raw_fd() == fd
        {
            return match client.dispatch() {
                Ok(changed) => changed,
                Err(_) => {
                    self.client = None;
                    self.reconnect();

                    true
                }
            };
        }

        if let Some(watch) = &mut self.watch
            && watch.as_fd().as_raw_fd() == fd
        {
            // Drain even while connected so the queue never fills; reconnect only when down.
            let appeared = watch.changed().unwrap_or(false);

            if appeared && self.client.is_none() {
                self.reconnect();
            }
        }

        false
    }

    /// One attempt. A refused or missing socket waits for the next watch event.
    /// A fresh client reports its snapshot once its initial queries are answered.
    fn reconnect(&mut self) {
        self.client = Client::connect(&self.path).ok();

        if self.client.is_some() {
            self.generation = self.generation.wrapping_add(1).max(1);
        }
    }
}
