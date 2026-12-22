//! Which input nodes a directory watch reports as new, gone or replaced.
use std::{
    fs::{self, Metadata},
    io,
    os::{
        fd::AsFd,
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Path, PathBuf},
};
use stilra_sys::{event::Poll, inotify::DirectoryWatch};

/// Clients opening and closing existing nodes (Steam polls controllers) wake nothing:
/// the watch reports nodes appearing, going away or changing access only.
pub(in crate::backend::kms) fn watch_nodes(
    poll: &Poll,
    directory: &Path,
    token: u64,
) -> io::Result<DirectoryWatch> {
    let watch = DirectoryWatch::nodes(&[directory.to_path_buf()])?;
    poll.watch(watch.as_fd(), token)?;

    Ok(watch)
}

/// Evdev node paths named by one drained batch of directory events.
#[derive(Debug, Default, PartialEq)]
pub(in crate::backend::kms) struct Changes {
    /// Events were lost or the directory itself changed: check everything.
    pub everything: bool,
    /// Nodes that went away or were replaced; an open device there may be stale.
    pub gone: Vec<PathBuf>,
    /// Nodes that appeared or changed access and may now be openable.
    pub openable: Vec<PathBuf>,
}

impl Changes {
    pub fn drain(watch: &DirectoryWatch, directory: &Path) -> io::Result<Self> {
        let mut changes = Self::default();

        watch.drain(|event| {
            if event.overflow() || event.directory_changed() {
                changes.everything = true;
            }

            let Some(name) = event
                .name
                .filter(|name| name.as_bytes().starts_with(b"event"))
            else {
                return;
            };
            let path = directory.join(name);

            // A node moved or created over an existing name replaces it.
            if event.removed() || event.appeared() {
                changes.gone.push(path.clone());
            }

            if event.appeared() || event.attributes() {
                changes.openable.push(path);
            }
        })?;

        Ok(changes)
    }

    /// Whether `path` needs an open attempt, given which paths hold an open device.
    pub fn wants(&self, path: &Path, open: impl Fn(&Path) -> bool) -> bool {
        (self.everything || self.openable.iter().any(|candidate| candidate == path)) && !open(path)
    }
}

/// File identity detects replacement even when udev reuses the event number.
#[derive(PartialEq, Eq)]
pub(in crate::backend::kms) struct Node {
    filesystem: u64,
    inode: u64,
}

impl From<Metadata> for Node {
    fn from(metadata: Metadata) -> Self {
        Self {
            filesystem: metadata.dev(),
            inode: metadata.ino(),
        }
    }
}

impl Node {
    pub fn replaced(&self, path: &Path) -> bool {
        fs::metadata(path).map(Self::from).ok().as_ref() != Some(self)
    }
}
