use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
};

use stilra_sys::{
    event::Poll,
    inotify::{DirectoryWatch, Watch},
};

use crate::{file::is_managed, managed};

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
    watch: SourceWatch,
}

enum SourceWatch {
    File(Watch),
    Managed(DirectoryWatch),
}

impl AsFd for WatchedConfig {
    fn as_fd(&self) -> BorrowedFd<'_> {
        match &self.watch {
            SourceWatch::File(watch) => watch.as_fd(),
            SourceWatch::Managed(watch) => watch.as_fd(),
        }
    }
}

impl WatchedConfig {
    pub fn open(path: impl Into<PathBuf>) -> io::Result<Self> {
        Self::open_source(path.into(), false)
    }

    /// Also watch the user copy when an app writes to the installed system default.
    pub fn open_writeback(path: impl Into<PathBuf>) -> io::Result<Self> {
        Self::open_source(path.into(), true)
    }

    fn open_source(path: PathBuf, writeback: bool) -> io::Result<Self> {
        let watch = if is_managed(&path) {
            let watch = DirectoryWatch::new(&[])?;
            watch.add(path.parent().unwrap())?;
            SourceWatch::Managed(watch)
        } else {
            let watched = if writeback {
                crate::edit_path(&path)
            } else {
                (&path as &Path).into()
            };
            SourceWatch::File(Watch::following(&watched)?)
        };

        Ok(Self { path, watch })
    }

    pub fn register(&self, poll: &Poll, token: u64) -> io::Result<()> {
        poll.watch(self.as_fd(), token)
    }

    /// Drain pending events and read at most one snapshot for the batch.
    pub fn on_ready<T>(&mut self, load: impl FnOnce(&Path) -> T) -> io::Result<Option<T>> {
        let changed = match &mut self.watch {
            SourceWatch::File(watch) => watch.changed()?,
            SourceWatch::Managed(watch) => {
                let mut changed = false;
                watch.drain(|event| {
                    changed |= event.overflow()
                        || event.name.is_some_and(|name| {
                            [
                                managed::SOURCE,
                                managed::LEGACY,
                                managed::LOCAL,
                                managed::BASELINE,
                            ]
                            .iter()
                            .any(|entry| name == *entry)
                        });
                })?;
                changed
            }
        };

        Ok(changed.then(|| load(&self.path)))
    }
}
