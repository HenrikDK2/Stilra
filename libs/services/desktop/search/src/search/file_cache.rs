//! Persistent file-name index: each directory's listing with the state it had when read.
//!
//! A walk replays a directory from here while its state still holds (one `stat` instead of
//! reading it), so only changed directories are read again.

use std::{
    collections::HashSet,
    ffi::OsStr,
    ops::Range,
    os::unix::ffi::OsStrExt,
    path::{Component, Path, PathBuf},
};

use crate::path_search::EntryKind;

use super::cache::{Reader, State, cache_file, put_bytes, put_path, put_u32, store};

const MAGIC: &[u8; 4] = b"SFN3";
const FILE: &str = "files";

/// One directory of a stored index, in visit order.
pub(super) struct StoredDir {
    pub(super) path: PathBuf,
    pub(super) state: State,
    pub(super) entries: Entries,
}

/// The names of a stored directory that were not read yet, in index order.
#[derive(Clone, Copy)]
pub(super) struct Entries {
    at: usize,
    left: usize,
}

impl Entries {
    pub(super) fn len(&self) -> usize {
        self.left
    }

    /// The range and kind of the next entry in the same immutable blob passed to `decode`.
    pub(super) fn next(&mut self, blob: &[u8]) -> Option<(Range<usize>, EntryKind)> {
        self.left = self.left.checked_sub(1)?;
        let mut reader = Reader::new(blob.get(self.at..)?);
        let (name, kind) = read_entry(&mut reader)?;
        self.at = blob.len() - reader.left();

        Some((self.at - name.len()..self.at, kind))
    }
}

/// One directory as stored, before its entries are read with [`entry`].
pub(super) struct Header<'a> {
    pub(super) path: &'a Path,
    pub(super) state: State,
    pub(super) entries: usize,
}

impl<'a> Header<'a> {
    /// The next directory while `left` counts any: `Some(None)` at the end, `None` when
    /// the cache is damaged.
    pub(super) fn take(reader: &mut Reader<'a>, left: &mut usize) -> Option<Option<Self>> {
        if *left == 0 {
            return Some(None);
        }
        *left -= 1;

        Some(Some(Self {
            path: reader.borrowed_path()?,
            state: State::take(reader)?,
            entries: reader.count()?,
        }))
    }
}

/// The stored bytes, for [`decode`] and [`directories`].
pub(super) fn read() -> Option<Vec<u8>> {
    use std::io::Read;
    let mut blob = Vec::new();
    stilra_sys::fs::open_regular(&cache_file(FILE)?)
        .ok()?
        .read_to_end(&mut blob)
        .ok()?;
    Some(blob)
}

/// A reader at the first directory, and how many follow. `None` for other roots.
pub(super) fn directories<'a, 'r>(
    blob: &'a [u8],
    mut roots: impl ExactSizeIterator<Item = &'r Path>,
) -> Option<(Reader<'a>, usize)> {
    let mut reader = Reader::new(blob.strip_prefix(MAGIC)?);

    if reader.count()? != roots.len() {
        return None;
    }

    for _ in 0..roots.len() {
        if Some(reader.borrowed_path()?) != roots.next() {
            return None;
        }
    }

    let count = reader.count()?;
    Some((reader, count))
}

/// The next name of a directory and whether it is a directory itself.
pub(super) fn entry<'a>(reader: &mut Reader<'a>) -> Option<(&'a OsStr, EntryKind)> {
    let (name, kind) = read_entry(reader)?;
    let bytes = name.as_bytes();
    if matches!(bytes, b"" | b"." | b"..") || bytes.iter().any(|byte| matches!(byte, b'/' | 0)) {
        return None;
    }
    Some((name, kind))
}

fn read_entry<'a>(reader: &mut Reader<'a>) -> Option<(&'a OsStr, EntryKind)> {
    let kind = match reader.u8()? {
        0 => EntryKind::File,
        1 => EntryKind::Directory,
        2 => EntryKind::Link,
        _ => return None,
    };
    Some((OsStr::from_bytes(reader.bytes()?), kind))
}

pub(super) fn save(blob: &[u8]) {
    if let Some(file) = cache_file(FILE) {
        let _ = store(&file, blob);
    }
}

/// The stored form of an index from its directories in visit order, each with its names in
/// index order. `roots` are the walk's starting points; a cache from other roots is unusable.
pub(super) fn encode<'a, N>(
    roots: &[PathBuf],
    dirs: impl ExactSizeIterator<Item = (&'a Path, &'a State, N)>,
) -> Vec<u8>
where
    N: ExactSizeIterator<Item = (&'a OsStr, EntryKind)>,
{
    let mut out = MAGIC.to_vec();
    put_u32(&mut out, roots.len());
    roots.iter().for_each(|root| put_path(&mut out, root));
    put_u32(&mut out, dirs.len());

    for (path, state, entries) in dirs {
        put_path(&mut out, path);
        state.put(&mut out);
        put_u32(&mut out, entries.len());

        for (name, kind) in entries {
            out.push(match kind {
                EntryKind::File => 0,
                EntryKind::Directory => 1,
                EntryKind::Link => 2,
                EntryKind::Other => unreachable!("Seek stores only files, directories and links"),
            });
            put_bytes(&mut out, name.as_bytes());
        }
    }

    out
}

/// Every directory of `blob`. `None` for a damaged cache or one from other roots.
pub(super) fn decode(blob: &[u8], roots: &[(PathBuf, bool)]) -> Option<Vec<StoredDir>> {
    let (mut reader, mut left) = directories(blob, roots.iter().map(|(root, _)| root.as_path()))?;
    let mut visited = HashSet::new();
    let mut dirs = Vec::new();

    while let Some(header) = Header::take(&mut reader, &mut left)? {
        if !visited.insert(header.path) || !roots.iter().any(|(root, recursive)| {
            header.path.strip_prefix(root).is_ok_and(|relative| {
                (relative.as_os_str().is_empty() || *recursive)
                    && relative.components().all(|part| matches!(part, Component::Normal(name) if !name.as_bytes().starts_with(b".")))
            })
        }) {
            return None;
        }
        let entries = Entries {
            at: blob.len() - reader.left(),
            left: header.entries,
        };

        for _ in 0..header.entries {
            entry(&mut reader)?;
        }

        dirs.push(StoredDir {
            path: header.path.to_path_buf(),
            state: header.state,
            entries,
        });
    }

    reader.done().then_some(dirs)
}

#[cfg(test)]
#[test]
fn persisted_rows_cannot_supply_names_outside_the_selected_roots() {
    let root = PathBuf::from("/home/work");
    let source = [(root.clone(), true)];
    let state = State::Unsettled;
    for outside in ["/outside", "/home/work/../outside", "/home/work/.hidden"] {
        let directory = Path::new(outside);
        let dirs = [(
            directory,
            &state,
            [(OsStr::new("notes"), EntryKind::File)].into_iter(),
        )];
        let blob = encode(std::slice::from_ref(&root), dirs.into_iter());
        assert!(decode(&blob, &source).is_none());
    }

    let dirs = [(
        root.as_path(),
        &state,
        [(OsStr::new("../notes"), EntryKind::File)].into_iter(),
    )];
    let blob = encode(std::slice::from_ref(&root), dirs.into_iter());
    assert!(decode(&blob, &source).is_none());
}
