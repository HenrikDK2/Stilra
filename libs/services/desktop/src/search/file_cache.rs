//! Persistent file-name index: each directory's listing with the state it had when read.
//!
//! A walk replays a directory from here while its state still holds (one `stat` instead of
//! reading it), so only changed directories are read again.

use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::PathBuf};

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

impl Cached {
    /// Same directories and names, whatever their states.
    pub(super) fn same_listing(&self, other: &Self) -> bool {
        self.dirs.len() == other.dirs.len()
            && self
                .dirs
                .iter()
                .zip(&other.dirs)
                .all(|(a, b)| a.path == b.path && a.entries == b.entries)
    }
}

pub(super) fn load(roots: &[PathBuf]) -> Option<Cached> {
    decode(&std::fs::read(cache_file(FILE)?).ok()?, roots)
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
    let mut reader = Reader::new(blob.strip_prefix(MAGIC)?);
    let stored: Option<Vec<PathBuf>> = (0..reader.count()?).map(|_| reader.path()).collect();

    if stored? != roots {
        return None;
    }

    let mut dirs = Vec::new();

    for _ in 0..reader.count()? {
        let path = reader.path()?;
        let state = State::take(&mut reader)?;
        let mut entries = Vec::new();

        for _ in 0..reader.count()? {
            let is_directory = reader.u8()? != 0;
            let name: Box<OsStr> = OsStr::from_bytes(reader.bytes()?).into();
            entries.push((name, is_directory));
        }

        dirs.push(CachedDir {
            path,
            state,
            entries,
        });
    }

    reader.done().then_some(Cached { dirs })
}
