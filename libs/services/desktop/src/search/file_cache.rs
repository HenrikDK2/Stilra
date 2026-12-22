//! Persistent file-name index: each directory's listing with the state it had when read.
//!
//! A walk replays a directory from here while its state still holds (one `stat` instead of
//! reading it), so only changed directories are read again.

use std::{
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use super::cache::{Reader, State, cache_file, put_bytes, put_path, put_u32, store};

const MAGIC: &[u8; 4] = b"SFN1";
const FILE: &str = "files";

/// One directory in visit order; entries in index order as `(name, is_directory)`.
pub(super) struct CachedDir {
    pub(super) path: PathBuf,
    pub(super) state: State,
    pub(super) entries: Vec<(Box<OsStr>, bool)>,
}

/// A whole index. `roots` are the walk's starting points; a cache from other roots is unusable.
pub(super) struct Cached {
    pub(super) dirs: Vec<CachedDir>,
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
    std::fs::read(cache_file(FILE)?).ok()
}

pub(super) fn load(roots: &[PathBuf]) -> Option<Cached> {
    decode(&read()?, roots)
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
pub(super) fn entry<'a>(reader: &mut Reader<'a>) -> Option<(&'a OsStr, bool)> {
    let is_directory = reader.u8()? != 0;
    Some((OsStr::from_bytes(reader.bytes()?), is_directory))
}

pub(super) fn save(roots: &[PathBuf], cached: &Cached) {
    if let Some(file) = cache_file(FILE) {
        let _ = store(&file, &encode(roots, cached));
    }
}

pub(super) fn encode(roots: &[PathBuf], cached: &Cached) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    put_u32(&mut out, roots.len());
    roots.iter().for_each(|root| put_path(&mut out, root));
    put_u32(&mut out, cached.dirs.len());

    for dir in &cached.dirs {
        put_path(&mut out, &dir.path);
        dir.state.put(&mut out);
        put_u32(&mut out, dir.entries.len());

        for (name, is_directory) in &dir.entries {
            out.push(u8::from(*is_directory));
            put_bytes(&mut out, name.as_bytes());
        }
    }

    out
}

pub(super) fn decode(blob: &[u8], roots: &[PathBuf]) -> Option<Cached> {
    let (mut reader, mut left) = directories(blob, roots.iter().map(PathBuf::as_path))?;
    let mut dirs = Vec::new();

    while let Some(header) = Header::take(&mut reader, &mut left)? {
        let entries = (0..header.entries)
            .map(|_| entry(&mut reader).map(|(name, is_directory)| (name.into(), is_directory)))
            .collect::<Option<_>>()?;

        dirs.push(CachedDir {
            path: header.path.to_path_buf(),
            state: header.state,
            entries,
        });
    }

    reader.done().then_some(Cached { dirs })
}
