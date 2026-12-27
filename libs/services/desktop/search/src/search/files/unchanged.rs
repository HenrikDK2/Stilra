//! Checks the persisted file-name index against the disk without building an index.
//!
//! The cache lists directories in the order the walk visits them, so the same walk can run
//! over the bytes of the cache: one `stat` for each directory, and a listing only where
//! that moved.

use std::{
    collections::VecDeque,
    ffi::{OsStr, OsString},
    io,
    path::Path,
};

use super::Scope;
use crate::path_search::{
    EntryKind,
    walk::{self, Directory, Reader},
};
use crate::search::{
    cache::State,
    file_cache::{self, Header},
};

/// Directories read again because their state moved while their listing did not, before a
/// new walk saves their new states. Below that, writing the cache costs more than the
/// reads: `$HOME` alone moves whenever a program replaces a file starting with a dot.
const REREAD_LIMIT: usize = 32;

/// A directory the walk visits: a root, or a name in a directory of the visible tree.
struct Place<'a> {
    parent: &'a Path,
    name: Option<&'a OsStr>,
    visible_tree: bool,
}

impl Place<'_> {
    fn is(&self, path: &Path) -> bool {
        match self.name {
            Some(name) => path.file_name() == Some(name) && path.parent() == Some(self.parent),
            None => path == self.parent,
        }
    }

    fn open(&self) -> io::Result<Reader> {
        let parent = Directory::root(self.parent.to_path_buf());
        let (handle, root) = parent
            .open()?
            .ok_or_else(|| io::Error::from(io::ErrorKind::PermissionDenied))?;
        let directory = if let Some(name) = self.name {
            parent.child(name, &root, Some(&handle))
        } else {
            return Reader::open(handle);
        };

        let (child_handle, _) = directory
            .open()?
            .ok_or_else(|| io::Error::from(io::ErrorKind::PermissionDenied))?;
        Reader::open(child_handle)
    }

    fn readable(&self) -> bool {
        self.open().is_ok()
    }
}

/// Whether a new walk from `roots` would list what `blob` holds. `None` for a damaged
/// cache or one from other roots.
pub(super) fn unchanged(roots: &[(std::path::PathBuf, bool)], blob: &[u8]) -> Option<bool> {
    let paths = roots.iter().map(|(path, _)| path.as_path());
    let (mut reader, count) = file_cache::directories(blob, paths)?;
    let mut left = count;
    let mut places: VecDeque<_> = roots
        .iter()
        .filter(|(path, _)| !walk::is_virtual_fs(path))
        .map(|(path, visible_tree)| Place {
            parent: path,
            name: None,
            visible_tree: *visible_tree,
        })
        .collect();
    let mut reread = 0;
    let mut next = Header::take(&mut reader, &mut left)?;

    while let Some(place) = places.pop_front() {
        let Some(header) = next.take_if(|header| place.is(header.path)) else {
            // Not readable when the index was made. It may be now.
            if place.readable() {
                return Some(false);
            }

            continue;
        };

        let mut disk = None;

        if !header.state.holds(&State::of(header.path, false)) {
            reread += 1;
            let Ok(entries) = place.open() else {
                return Some(false);
            };

            if reread > REREAD_LIMIT {
                return Some(false);
            }

            disk = Some(entries);
        }

        for _ in 0..header.entries {
            let (name, kind) = file_cache::entry(&mut reader)?;

            if let Some(disk) = &mut disk
                && !listed(disk, place.visible_tree).is_some_and(|entry| {
                    entry.is_ok_and(|(found, found_kind)| found == name && found_kind == kind)
                })
            {
                return Some(false);
            }

            if kind == EntryKind::Directory && place.visible_tree {
                let child = header.path.join(name);
                if !walk::is_virtual_fs(&child) {
                    places.push_back(Place {
                        parent: header.path,
                        name: Some(name),
                        visible_tree: true,
                    });
                }
            }
        }

        if disk.is_some_and(|mut disk| listed(&mut disk, place.visible_tree).is_some()) {
            return Some(false);
        }

        next = Header::take(&mut reader, &mut left)?;
    }

    Some(next.is_none() && reader.done())
}

fn listed(
    entries: &mut Reader,
    visible_tree: bool,
) -> Option<std::io::Result<(OsString, EntryKind)>> {
    let scope = if visible_tree {
        Scope::VisibleTree
    } else {
        Scope::GameFolders
    };
    loop {
        match entries.next(false)? {
            Ok(Some((name, kind))) if scope.includes(kind) => return Some(Ok((name, kind))),
            Ok(_) => {}
            Err(error) => return Some(Err(error)),
        }
    }
}

#[cfg(test)]
mod tests;
