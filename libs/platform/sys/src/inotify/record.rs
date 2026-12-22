//! Borrowed inotify records from one kernel read.

use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

use super::{
    EVENT_HEADER_SIZE, EVENT_MASK, EVENT_NAME_LENGTH, EVENT_WATCH, IN_ATTRIB, IN_CREATE, IN_DELETE,
    IN_MOVED_FROM, IN_MOVED_TO, IN_Q_OVERFLOW,
};

const IN_DELETE_SELF: u32 = 0x0000_0400;
const IN_MOVE_SELF: u32 = 0x0000_0800;
const IN_IGNORED: u32 = 0x0000_8000;
pub(super) const SELF_EVENTS: u32 = IN_DELETE_SELF | IN_MOVE_SELF;

/// A watch descriptor scoped to its inotify instance.
///
/// ```no_run
/// # use stilra_sys::inotify::DirectoryWatch;
/// let watch = DirectoryWatch::new(&[])?;
/// let id = watch.add(std::path::Path::new("/tmp"))?;
/// watch.remove(id)?;
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct WatchId(pub(super) i32);

/// A directory change, delivered to the callback of `DirectoryWatch::drain`.
///
/// ```no_run
/// # use stilra_sys::inotify::DirectoryWatch;
/// let watch = DirectoryWatch::new(&[])?;
/// watch.drain(|event| {
///     if let Some(name) = event.name {
///         println!("Changed: {name:?}");
///     }
/// })?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct DirectoryEvent<'a> {
    pub watch: Option<WatchId>,
    pub name: Option<&'a OsStr>,
    mask: u32,
}

impl DirectoryEvent<'_> {
    /// True when events were lost and watched directories must be rescanned.
    pub fn overflow(&self) -> bool {
        self.mask & IN_Q_OVERFLOW != 0
    }

    /// True when the entry was created or moved in, possibly over an existing name.
    pub fn appeared(&self) -> bool {
        self.mask & (IN_CREATE | IN_MOVED_TO) != 0
    }

    /// True when the entry was deleted or moved out.
    pub fn removed(&self) -> bool {
        self.mask & (IN_DELETE | IN_MOVED_FROM) != 0
    }

    /// True when the entry's metadata changed, such as its permissions or ACL.
    pub fn attributes(&self) -> bool {
        self.mask & IN_ATTRIB != 0
    }

    /// True when the directory itself moved or its watch ended.
    pub fn directory_changed(&self) -> bool {
        self.mask & (SELF_EVENTS | IN_IGNORED) != 0
    }
}

pub(super) fn records(mut bytes: &[u8]) -> impl Iterator<Item = DirectoryEvent<'_>> {
    std::iter::from_fn(move || {
        let header = bytes.get(..EVENT_HEADER_SIZE)?;
        let watch = i32::from_ne_bytes(header[EVENT_WATCH].try_into().expect("four bytes"));
        let mask = u32::from_ne_bytes(header[EVENT_MASK].try_into().expect("four bytes"));
        let length =
            u32::from_ne_bytes(header[EVENT_NAME_LENGTH].try_into().expect("four bytes")) as usize;
        let (padded, remaining) = bytes[EVENT_HEADER_SIZE..].split_at_checked(length)?;
        let name = padded.split(|&byte| byte == 0).next().unwrap_or_default();
        bytes = remaining;

        Some(DirectoryEvent {
            watch: (watch >= 0).then_some(WatchId(watch)),
            name: (!name.is_empty()).then(|| OsStr::from_bytes(name)),
            mask,
        })
    })
}
