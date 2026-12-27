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
                    let was_ready = client.snapshot.available;
                    self.client = None;
                    if was_ready {
                        self.reconnect();
                    }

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

#[cfg(test)]
mod tests {
    use super::Link;
    use std::{
        os::{fd::AsRawFd, unix::fs::PermissionsExt},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };
    use stilra_os_api::private_socket;
    use stilra_sys::event::Timer;

    #[test]
    fn failed_handshake_does_not_busy_loop_reconnecting() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("stilra-pulse-link-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let socket_path = dir.join("native");
        let listener = private_socket::bind_stream(&socket_path).unwrap();

        let accepts = Arc::new(AtomicUsize::new(0));
        let accepts_server = accepts.clone();
        let (reject_tx, reject_rx) = std::sync::mpsc::channel::<()>();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let server = thread::spawn(move || {
            let mut held = Vec::new();
            let mut rejecting = false;
            while stop_rx.try_recv().is_err() {
                if !rejecting && reject_rx.try_recv().is_ok() {
                    rejecting = true;
                    held.clear();
                }
                if let Ok((stream, _)) = listener.accept() {
                    accepts_server.fetch_add(1, Ordering::SeqCst);
                    if rejecting {
                        // Reject immediately by closing before AUTH succeeds.
                        drop(stream);
                    } else {
                        held.push(stream);
                    }
                } else {
                    Timer::sleep(Duration::from_millis(1)).unwrap();
                }
            }
        });

        let mut link = Link::new(&socket_path);
        assert!(link.client.is_some(), "initial connect should succeed");
        let client_fd = link.client.as_ref().unwrap().fd().as_raw_fd();

        // Wait until the server has accepted, then close the connection before AUTH succeeds.
        for _ in 0..500 {
            if accepts.load(Ordering::SeqCst) >= 1 {
                break;
            }
            Timer::sleep(Duration::from_millis(1)).unwrap();
        }
        assert_eq!(accepts.load(Ordering::SeqCst), 1);
        let _ = reject_tx.send(());

        // Dispatching the closed uninitialized client must drop it and NOT reconnect.
        for _ in 0..50 {
            if link.dispatch(client_fd) {
                break;
            }
            Timer::sleep(Duration::from_millis(1)).unwrap();
        }
        assert!(
            link.client.is_none(),
            "uninitialized client disconnect must wait for watch instead of reconnecting"
        );
        Timer::sleep(Duration::from_millis(10)).unwrap();
        assert_eq!(
            accepts.load(Ordering::SeqCst),
            1,
            "must not reconnect in a busy loop"
        );

        let _ = stop_tx.send(());
        let _ = server.join();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
