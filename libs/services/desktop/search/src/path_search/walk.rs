//! Open explicitly selected roots and descend relative to the parent already read,
//! using BFS with bounded open parent descriptors and a virtual-filesystem guard.

use std::{
    collections::VecDeque,
    ffi::{OsStr, OsString},
    fs::{self, File, ReadDir},
    io,
    os::fd::AsRawFd,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use stilra_sys::fs::{open_directory, open_regular, open_search_directory};

use super::{EntryKind, Metadata};

/// Maximum queued directories that may keep their parent descriptor open simultaneously.
/// Beyond this frontier size, children re-traverse safely from the root FD using `O_NOFOLLOW`.
pub(crate) const MAX_BUFFERED_PARENTS: usize = 64;

/// Kernel virtual filesystems that recursive searches must never descend into.
pub(crate) fn is_virtual_fs(path: &Path) -> bool {
    [Path::new("/proc"), Path::new("/sys"), Path::new("/dev")]
        .iter()
        .any(|virtual_root| path.starts_with(virtual_root))
}

pub(crate) struct Root {
    pub path: PathBuf,
    canonical: PathBuf,
    handle: Arc<File>,
}

impl Root {
    pub(crate) fn is_virtual_child(&self, child_path: &Path) -> bool {
        if is_virtual_fs(child_path) {
            return true;
        }

        child_path
            .strip_prefix(&self.path)
            .is_ok_and(|relative| is_virtual_fs(&self.canonical.join(relative)))
    }
}

pub(crate) struct Directory {
    pub path: PathBuf,
    root: Option<Arc<Root>>,
    parent: Option<Arc<File>>,
}

impl Directory {
    pub fn root(path: PathBuf) -> Self {
        Self {
            path,
            root: None,
            parent: None,
        }
    }

    pub fn root_path(&self) -> &Path {
        self.root.as_ref().map_or(self.path.as_path(), |r| &r.path)
    }

    pub fn child(&self, name: &OsStr, root: &Arc<Root>, parent: Option<&Arc<File>>) -> Self {
        Self {
            path: self.path.join(name),
            root: Some(root.clone()),
            parent: parent.cloned(),
        }
    }

    pub fn open(&self) -> io::Result<Option<(Arc<File>, Arc<Root>)>> {
        if let Some(root) = &self.root {
            if root.is_virtual_child(&self.path) {
                return Ok(None);
            }

            let handle = if let Some(parent) = &self.parent {
                let name = self
                    .path
                    .file_name()
                    .expect("an enumerated child has a name");
                open_directory(&descriptor(parent).join(name)).map(Arc::new)?
            } else {
                open_relative_nofollow(&root.handle, &root.path, &self.path)?
            };

            return Ok(Some((handle, root.clone())));
        }

        // A user may deliberately start in a directory reached through a link.
        let canonical = self.path.canonicalize()?;
        if is_virtual_fs(&canonical) {
            return Ok(None);
        }

        let handle = Arc::new(open_directory(&canonical)?);
        let root = Arc::new(Root {
            path: self.path.clone(),
            canonical,
            handle: handle.clone(),
        });
        Ok(Some((handle, root)))
    }
}

fn open_relative_nofollow(
    root_fd: &Arc<File>,
    root_path: &Path,
    target: &Path,
) -> io::Result<Arc<File>> {
    let relative = target
        .strip_prefix(root_path)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Path outside search root"))?;
    let mut parts = relative.components().peekable();
    let mut current = root_fd.clone();

    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Non-normal path component",
            ));
        };

        let next_path = descriptor(&current).join(name);
        if parts.peek().is_some() {
            current = Arc::new(open_search_directory(&next_path)?);
        } else {
            return open_directory(&next_path).map(Arc::new);
        }
    }

    Ok(current)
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

    pub fn open_regular(&self, name: &OsStr) -> io::Result<File> {
        open_regular(&descriptor(&self.handle).join(name))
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

/// Step-by-step breadth-first directory walker with TOCTOU-safe `O_NOFOLLOW` traversal
/// and kernel virtual-filesystem exclusion.
pub struct TreeWalker {
    pending: VecDeque<Directory>,
    hidden: bool,
}

impl TreeWalker {
    pub fn new(roots: impl IntoIterator<Item = PathBuf>, hidden: bool) -> Self {
        let pending = roots
            .into_iter()
            .filter(|path| !is_virtual_fs(path))
            .map(Directory::root)
            .collect();
        Self { pending, hidden }
    }

    pub fn next_dir(&mut self) -> Option<Result<DirReader, (PathBuf, io::Error)>> {
        while let Some(directory) = self.pending.pop_front() {
            if is_virtual_fs(&directory.path) {
                continue;
            }

            let opened = match directory.open() {
                Ok(Some(opened)) => opened,
                Ok(None) => continue,
                Err(error) => return Some(Err((directory.path, error))),
            };
            let (handle, root) = opened;

            match Reader::open(handle) {
                Ok(reader) => {
                    let depth = directory.path.components().count();
                    return Some(Ok(DirReader {
                        directory,
                        root,
                        reader,
                        depth,
                        hidden: self.hidden,
                    }));
                }
                Err(error) => return Some(Err((directory.path, error))),
            }
        }

        None
    }

    /// Enqueue a child directory discovered inside `dir`, skipping virtual filesystems
    /// and capping live parent descriptors.
    pub fn push_child(&mut self, dir: &DirReader, name: &OsStr) {
        let child_path = dir.directory.path.join(name);
        if dir.root.is_virtual_child(&child_path) {
            return;
        }

        let parent = (self.pending.len() < MAX_BUFFERED_PARENTS).then_some(&dir.reader.handle);
        self.pending
            .push_back(dir.directory.child(name, &dir.root, parent));
    }
}

/// One open directory yielded by [`TreeWalker::next_dir`].
pub struct DirReader {
    directory: Directory,
    root: Arc<Root>,
    reader: Reader,
    depth: usize,
    hidden: bool,
}

impl DirReader {
    pub fn path(&self) -> &Path {
        &self.directory.path
    }

    pub fn root(&self) -> &Path {
        self.directory.root_path()
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn next_entry(&mut self) -> Option<io::Result<Option<(OsString, EntryKind)>>> {
        self.reader.next(self.hidden)
    }

    pub fn metadata(&self, name: &OsStr) -> io::Result<Metadata> {
        self.reader.metadata(name).map(|metadata| Metadata {
            size: metadata.len(),
            modified: (metadata.mtime() >= 0).then(|| metadata.mtime()),
        })
    }

    /// Open a regular file inside this directory without following symlinks.
    pub fn open_regular(&self, name: &OsStr) -> io::Result<File> {
        self.reader.open_regular(name)
    }
}

fn descriptor(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}
