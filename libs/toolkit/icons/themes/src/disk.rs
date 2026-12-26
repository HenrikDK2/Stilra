//! Per-user disk cache of theme icon rasters shared by every Stilra app.
//!
//! Entries live in one pack, `$XDG_CACHE_HOME/stilra/icons/<scope>/<stamp>/pack`. The scope
//! hashes the requested themes and the icon search directories; its `roots` file lists the
//! theme roots of the resolved inheritance chain. The stamp hashes the `stat` of every
//! search directory and listed root, so an installed, removed or rebuilt theme starts a
//! new stamp. Each raster entry also records its source file, which is checked on a hit.
//!
//! Every directory is the user's own, mode 0700; files are 0600, opened without
//! following links, and size- and format-checked. Anything unexpected reads as unknown,
//! so the caller falls back to the normal theme lookup.

mod entry;
mod pack;
mod stamp;

use super::load::Raster;
use std::{
    collections::{HashSet, VecDeque},
    fs::{self, DirBuilder, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
    sync::atomic::{AtomicU32, Ordering},
};

pub use entry::Cached;
use pack::Pack;
use stamp::Fnv;

/// Bumped when the entry format or the raster pipeline changes.
const VERSION: &str = "stilra-icons-2";
const PACK_FILE: &str = "pack";
const ROOTS_FILE: &str = "roots";
const MAX_ROOTS_FILE: u64 = 64 << 10;
/// Entries one process may write; a client cycling app IDs cannot fill the disk.
const WRITE_BUDGET: u32 = 512;
/// Stale stamp directories removed at most when a new stamp starts.
const MAX_PRUNE: usize = 16;
/// Search directories checked per process at most, bounding the `stat` calls a stamp
/// costs. Sessions use about 20; 265-entry development shells still gain from the cache.
const MAX_DIRS: usize = 1024;
/// Entries queued before a background thread writes them.
const BATCH: usize = 32;

/// Share the exact source identity and pixels with the background writer.
type Record = (u64, Arc<Vec<u8>>);
const RECENT_BYTES: usize = 2 << 20;

pub struct Disk {
    scope: PathBuf,
    icon_dirs: Vec<PathBuf>,
    pixmaps: Vec<PathBuf>,
    /// Directory of the current stamp, once the theme chain is known.
    stamp: Option<PathBuf>,
    /// The current stamp's pack, opened on first use; `None` inside when unreadable.
    pack: Option<Option<Pack>>,
    writes: u32,
    /// Misses stored once. They expire within seconds, so a repeat is not worth a write.
    misses: HashSet<u64>,
    /// Entries not yet written; writing never delays the caller's first frame.
    pending: Vec<Record>,
    recent: VecDeque<Record>,
    bytes: usize,
}

impl Disk {
    /// `None` when the cache directory is missing, unsafe or not the user's own.
    pub fn open(requested: &[&str], icon_dirs: &[PathBuf], pixmaps: &[PathBuf]) -> Option<Self> {
        Self::open_in(
            &stilra_os_api::xdg::cache_home()?,
            requested,
            icon_dirs,
            pixmaps,
        )
    }

    pub(super) fn open_in(
        cache: &Path,
        requested: &[&str],
        icon_dirs: &[PathBuf],
        pixmaps: &[PathBuf],
    ) -> Option<Self> {
        if icon_dirs.len() + pixmaps.len() > 2 * MAX_DIRS
            || stamp::dirs(icon_dirs, pixmaps) > MAX_DIRS
        {
            return None;
        }

        let owned = fs::metadata(cache).ok()?;

        if !owned.is_dir() || owned.uid() != stilra_sys::peercred::effective_uid() {
            return None;
        }

        let mut scope = Fnv::new(VERSION);
        requested.iter().for_each(|name| scope.text(name));
        icon_dirs
            .iter()
            .chain(pixmaps)
            .for_each(|dir| scope.path(dir));

        let stilra = private_dir(&cache.join("stilra"))?;
        let icons = private_dir(&stilra.join("icons"))?;
        let scope = private_dir(&icons.join(scope.hex()))?;
        let mut disk = Self {
            scope,
            icon_dirs: icon_dirs.to_vec(),
            pixmaps: pixmaps.to_vec(),
            stamp: None,
            pack: None,
            writes: 0,
            misses: HashSet::new(),
            pending: Vec::new(),
            recent: VecDeque::new(),
            bytes: 0,
        };

        if let Some(roots) = disk.recorded_roots() {
            disk.stamp = Some(disk.scope.join(disk.stamp_name(&roots)));
        }

        Some(disk)
    }

    /// Records the roots of the resolved theme chain, moving to their stamp.
    pub fn adopt(&mut self, roots: &[&Path]) {
        self.pending.clear();
        self.recent.clear();
        self.misses.clear();
        self.bytes = 0;
        self.stamp = None;
        let roots: Option<Vec<PathBuf>> = roots
            .iter()
            .map(|root| {
                let text = root.to_str()?;
                (!text.contains('\n')).then(|| PathBuf::from(text))
            })
            .collect();

        let Some(roots) = roots else { return };

        if self.recorded_roots().as_ref() != Some(&roots) {
            let text: Vec<&str> = roots.iter().filter_map(|root| root.to_str()).collect();
            let _ = write_private(&self.scope, ROOTS_FILE, text.join("\n").as_bytes());
        }

        let stamp = self.stamp_name(&roots);
        let path = self.scope.join(&stamp);

        if !path.is_dir() {
            prune(&self.scope, &stamp);
        }

        self.stamp = Some(path);
        self.pack = None;
    }

    pub fn get(&mut self, key: &str) -> Cached {
        let Some(stamp) = &self.stamp else {
            return Cached::Unknown;
        };
        let hash = key_hash(key);
        if let Some((_, bytes)) = self.recent.iter().rev().find(|record| record.0 == hash) {
            return entry::decode(bytes, key).unwrap_or(Cached::Unknown);
        }
        let pack = self
            .pack
            .get_or_insert_with(|| Pack::open(&stamp.join(PACK_FILE)));

        pack.as_ref()
            .map_or(Cached::Unknown, |pack| pack.get(hash, key))
    }

    /// Queues a raster from `source`, or that the theme has no icon for `key` (`None`).
    /// Queued entries are written on a background thread.
    pub fn put(&mut self, key: &str, found: Option<(&Path, &Raster)>) {
        if self.stamp.is_none() || self.writes >= WRITE_BUDGET {
            return;
        }

        let hash = key_hash(key);

        if found.is_none() && self.misses.contains(&hash) {
            return;
        }

        let Some(bytes) = entry::encode(key, found) else {
            return;
        };

        if found.is_none() {
            self.misses.insert(hash);
        }

        self.writes += 1;
        self.bytes += bytes.len();
        let record = (hash, Arc::new(bytes));
        self.pending.push(record.clone());
        self.recent.push_back(record);
        while self.recent.len() > BATCH || self.bytes > RECENT_BYTES {
            let Some((_, old)) = self.recent.pop_front() else {
                break;
            };
            self.bytes -= old.len();
        }

        if self.pending.len() >= BATCH {
            self.write_later();
        }
    }

    /// Writes queued entries on this thread.
    pub fn flush(&mut self) {
        if let Some(stamp) = &self.stamp
            && !self.pending.is_empty()
        {
            write_entries(stamp, std::mem::take(&mut self.pending));
        }
    }

    /// Writes queued entries on a background thread.
    pub fn write_later(&mut self) {
        let (Some(stamp), false) = (&self.stamp, self.pending.is_empty()) else {
            return;
        };
        let stamp = stamp.clone();
        let pending = std::mem::take(&mut self.pending);

        if cfg!(test) {
            write_entries(&stamp, pending);
        } else {
            let _ = std::thread::Builder::new()
                .name("icon-cache".into())
                .spawn(move || write_entries(&stamp, pending));
        }
    }

    fn recorded_roots(&self) -> Option<Vec<PathBuf>> {
        let path = self.scope.join(ROOTS_FILE);
        let file = entry::open_private(&path, MAX_ROOTS_FILE)?;
        let text = String::from_utf8(entry::read_all(file, MAX_ROOTS_FILE)?).ok()?;

        Some(text.lines().map(PathBuf::from).collect())
    }

    fn stamp_name(&self, roots: &[PathBuf]) -> String {
        stamp::stamp(roots, &self.icon_dirs, &self.pixmaps)
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        self.write_later();
    }
}

/// Merges `entries` into the pack of a private `stamp` directory, creating it if needed.
/// Concurrent writers may drop each other's entries; those are looked up and stored again.
fn write_entries(stamp: &Path, entries: Vec<Record>) {
    if private_dir(stamp).is_none() {
        return;
    }

    let path = stamp.join(PACK_FILE);
    let mut merged = Pack::open(&path)
        .map(|pack| pack.entries())
        .unwrap_or_default();

    for (hash, bytes) in entries {
        if merged.len() >= pack::MAX_ENTRIES && !merged.contains_key(&hash) {
            continue;
        }

        merged.insert(hash, Arc::unwrap_or_clone(bytes));
    }

    if let Some(bytes) = pack::encode(&merged) {
        let _ = write_private(stamp, PACK_FILE, &bytes);
    }
}

/// The key of one raster: icon name, logical size, scale and search mode.
pub fn key(name: &str, size: u32, scale: u32, applications: bool) -> String {
    format!("{name}\n{size}\n{scale}\n{}", u8::from(applications))
}

fn key_hash(key: &str) -> u64 {
    let mut hash = Fnv::new(VERSION);
    hash.text(key);
    hash.value()
}

/// Creates `path` as a 0700 directory if needed; `None` unless it is a real directory
/// owned by this user and closed to everyone else.
fn private_dir(path: &Path) -> Option<PathBuf> {
    if is_private_dir(path) {
        return Some(path.to_path_buf());
    }

    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return None,
    }

    is_private_dir(path).then(|| path.to_path_buf())
}

/// Whether `path` is a directory, not a link, owned by this user and closed to others.
fn is_private_dir(path: &Path) -> bool {
    stilra_sys::fs::open_directory(path)
        .and_then(|directory| directory.metadata())
        .is_ok_and(|info| {
            info.uid() == stilra_sys::peercred::effective_uid() && info.mode() & 0o077 == 0
        })
}

/// Writes a 0600 file next to its final name and renames it into place.
fn write_private(directory: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    static WRITES: AtomicU32 = AtomicU32::new(0);
    let serial = WRITES.fetch_add(1, Ordering::Relaxed);
    let temporary = directory.join(format!(".{name}.{}.{serial}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(entry::O_NOFOLLOW)
        .open(&temporary)?;
    let written = file
        .write_all(bytes)
        .and_then(|()| fs::rename(&temporary, directory.join(name)));

    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }

    written
}

/// Removes stamp directories other than `keep`; running apps of an older stamp fall back.
fn prune(scope: &Path, keep: &str) {
    let Ok(children) = fs::read_dir(scope) else {
        return;
    };

    for child in children.flatten().take(MAX_PRUNE) {
        let stale = child.file_name() != keep
            && child
                .file_type()
                .is_ok_and(|kind| kind.is_dir() && !kind.is_symlink());

        if stale {
            let _ = fs::remove_dir_all(child.path());
        }
    }
}

#[cfg(test)]
mod tests;
