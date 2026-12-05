use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
};

use stilra_sys::{event::Poll, inotify::Watch};

/// Config path and its parent-directory watch. Atomic replacement is handled
/// by the watch. The caller still owns parsing, fallback policy and application
/// of a complete config snapshot.
///
/// ```no_run
/// use stilra_config::WatchedConfig;
/// use stilra_sys::event::Poll;
///
/// # fn main() -> std::io::Result<()> {
/// let poll = Poll::new()?;
/// let mut config = WatchedConfig::open("/home/user/.config/stilra/config")?;
/// config.register(&poll, 1)?;
/// // In the event loop, when token 1 is ready:
/// if let Some(snapshot) = config.on_ready(|path| std::fs::read_to_string(path))? {
///     println!("{}", snapshot?);
/// }
/// # Ok(())
/// # }
/// ```
pub struct WatchedConfig {
    path: PathBuf,
    watch: Watch,
}

impl AsFd for WatchedConfig {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.watch.as_fd()
    }
}

impl WatchedConfig {
    pub fn open(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        let watch = Watch::new(&path)?;

        Ok(Self { path, watch })
    }

    pub fn register(&self, poll: &Poll, token: u64) -> io::Result<()> {
        poll.watch(self.watch.as_fd(), token)
    }

    /// Drain pending events and read at most one snapshot for the batch.
    pub fn on_ready<T>(&mut self, load: impl FnOnce(&Path) -> T) -> io::Result<Option<T>> {
        Ok(self.watch.changed()?.then(|| load(&self.path)))
    }
}
