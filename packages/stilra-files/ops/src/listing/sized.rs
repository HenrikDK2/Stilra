use std::{
    collections::HashMap,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use files_core::Entries;

/// Maximum entries stat'd inline during a default (non-size-sorted) listing.
/// Covers almost all directories in ~0.1-1.5 ms while keeping giant directories fast.
pub(crate) const INLINE_STAT_LIMIT: usize = 2_048;

/// Folder sizes already known for a listing.
///
/// ```text
/// let sizing = files_ops::listing::Sizing::default();
/// assert!(sizing.known.is_empty());
/// ```
#[derive(Default)]
pub struct Sizing {
    /// Last measured total and folder modification time, by folder name.
    pub known: HashMap<OsString, (u64, Option<i64>)>,
}

/// Lists `path` with every entry's metadata and the folder sizes already known, so a
/// size-sorted view orders remembered folders on its first frame. A known size is reused
/// only while the folder's modification time is unchanged. Other folders stay unmeasured
/// for the folder-size worker, which fills them in after the listing is shown.
pub fn list_sized(path: &Path, sizing: &Sizing) -> io::Result<Entries> {
    list_sized_complete(path, sizing).map(|(entries, _)| entries)
}

/// Lists `path` with full metadata and reports whether every entry's stat succeeded.
pub(crate) fn list_sized_complete(path: &Path, sizing: &Sizing) -> io::Result<(Entries, bool)> {
    list_bounded(path, sizing, usize::MAX)
}

/// Lists `path` and stats up to [`INLINE_STAT_LIMIT`] entries inline while applying known
/// folder sizes. Returns `(entries, metadata_complete)`, where `metadata_complete` is true
/// only if every entry in the directory received metadata inline.
pub(crate) fn list_with_sizes(path: &Path, sizing: &Sizing) -> io::Result<(Entries, bool)> {
    list_bounded(path, sizing, INLINE_STAT_LIMIT)
}

fn list_bounded(path: &Path, sizing: &Sizing, limit: usize) -> io::Result<(Entries, bool)> {
    // opt-switch: owner=lead since=2026-12-17
    if stilra_sys::opt!("files-list-fused-stat") {
        stilra_sys::opt_active!("files-list-fused-stat");
        return list_fused_bounded(path, sizing, limit);
    }

    list_unfused_bounded(path, sizing, limit)
}

fn list_unfused_bounded(path: &Path, sizing: &Sizing, limit: usize) -> io::Result<(Entries, bool)> {
    let mut entries = super::list(path)?;
    // Keep only IDs across updates. Names stay in the listing's byte arena.
    let mut ids = Vec::with_capacity(entries.len());
    ids.extend(entries.all());
    let mut file: PathBuf = path.to_owned();
    let mut complete = ids.len() <= limit;

    for id in ids.into_iter().take(limit) {
        let Some(name) = entries.name(id) else {
            continue;
        };
        let Some(data) = super::read_metadata(&mut file, name) else {
            complete = false;
            continue;
        };
        let known = if data.kind.is_directory() {
            sizing.known.get(name)
        } else {
            None
        };

        entries.set_kind(id, data.kind);
        entries.set_metadata(id, data.size, data.modified);

        if let Some(&(bytes, modified)) = known
            && modified == data.modified
        {
            entries.estimate_directory_size(id, bytes);
        }
    }

    Ok((entries, complete))
}

/// One pass: each directory entry's metadata comes from `fstatat` on the open directory
/// (std's `DirEntry::metadata`, no symlink follow) instead of a second walk of the full
/// path per entry.
fn list_fused_bounded(path: &Path, sizing: &Sizing, limit: usize) -> io::Result<(Entries, bool)> {
    let mut entries = Entries::default();
    let mut count = 0usize;
    let mut complete = true;

    for item in fs::read_dir(path)? {
        let item = item?;
        let name = item.file_name();

        if count >= limit {
            complete = false;

            if let Ok(file_type) = item.file_type() {
                entries.push(&name, super::kind(file_type));
            }

            continue;
        }

        count += 1;

        let Ok(data) = item.metadata() else {
            complete = false;
            if let Ok(file_type) = item.file_type() {
                entries.push(&name, super::kind(file_type));
            }
            continue;
        };
        let data = super::from_stat(&data);
        let Some(id) = entries.push(&name, data.kind) else {
            continue;
        };

        entries.set_metadata(id, data.size, data.modified);

        if data.kind.is_directory()
            && let Some(&(bytes, modified)) = sizing.known.get(name.as_os_str())
            && modified == data.modified
        {
            entries.estimate_directory_size(id, bytes);
        }
    }

    Ok((entries, complete))
}

#[cfg(test)]
mod tests;
