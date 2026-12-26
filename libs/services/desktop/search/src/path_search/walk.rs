//! Open explicitly selected roots and descend relative to the parent already read.

use std::{
    ffi::{OsStr, OsString},
    fs::{self, File, ReadDir},
    io,
    os::fd::AsRawFd,
    path::PathBuf,
    sync::Arc,
};

use super::EntryKind;
use stilra_sys::fs::open_directory;

pub(crate) struct Directory {
    pub path: PathBuf,
    parent: Option<Arc<File>>,
}

impl Directory {
    pub fn root(path: PathBuf) -> Self {
        Self { path, parent: None }
    }

    pub fn child(&self, name: &OsStr, parent: &Arc<File>) -> Self {
        Self {
            path: self.path.join(name),
            parent: Some(parent.clone()),
        }
    }

    pub fn open(&self) -> io::Result<Arc<File>> {
        let path = if let Some(parent) = &self.parent {
            let name = self
                .path
                .file_name()
                .expect("an enumerated child has a name");
            descriptor(parent).join(name)
        } else {
            // A user may deliberately start in a directory reached through a link.
            self.path.canonicalize()?
        };
        open_directory(&path).map(Arc::new)
    }
}

pub(crate) struct Reader {
    pub handle: Arc<File>,
    entries: ReadDir,
}

impl Reader {
    pub fn open(handle: Arc<File>) -> io::Result<Self> {
        let entries = fs::read_dir(descriptor(&handle))?;
        Ok(Self { handle, entries })
    }

    pub fn metadata(&self, name: &OsStr) -> io::Result<fs::Metadata> {
        fs::symlink_metadata(descriptor(&self.handle).join(name))
    }

    pub fn next(&mut self, hidden: bool) -> Option<io::Result<Option<(OsString, EntryKind)>>> {
        let entry = self.entries.next()?;
        Some(entry.and_then(|entry| {
            let name = entry.file_name();
            if !hidden && name.as_encoded_bytes().starts_with(b".") {
                return Ok(None);
            }

            let kind = EntryKind::from(entry.file_type()?);
            Ok(Some((name, kind)))
        }))
    }
}

fn descriptor(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}
