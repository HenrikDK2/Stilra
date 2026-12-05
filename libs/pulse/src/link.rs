use super::Client;
use std::{
    os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd},
    path::{Path, PathBuf},
};

use stilra_sys::inotify::Watch;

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
