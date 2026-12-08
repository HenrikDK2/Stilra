use std::{
    collections::HashMap,
    ffi::OsString,
    io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use files_core::Entries;
use stilra_os::file_usage::Usage;

/// Folder sizes already known for a listing, and the flag that ends measuring early.
///
/// ```
/// let sizing = files_ops::listing::Sizing::default();
/// assert!(sizing.known.is_empty());
/// ```
#[derive(Default)]
pub struct Sizing {
    /// Last measured total and folder modification time, by folder name.
    pub known: HashMap<OsString, (u64, Option<i64>)>,
    /// Set to stop measuring. Folders not measured by then stay unmeasured.
    pub stop: Arc<AtomicBool>,
}

/// Lists `path` with every entry's metadata and folder size, so the caller can show the
/// final size order at once. A known size is reused when the folder's modification time
/// is unchanged; other folders are measured until `sizing.stop` is set.
pub fn list_sized(path: &Path, sizing: Sizing) -> io::Result<Entries> {
    let mut entries = super::list(path)?;
    // `find` needs the name index that only `view` builds, so pair rows by position.
    let (ids, names): (Vec<_>, Vec<OsString>) = entries
        .all()
        .filter_map(|id| Some((id, entries.name(id)?.to_owned())))
        .unzip();
    let mut folders = Vec::new();

    for (id, (name, data)) in ids.into_iter().zip(super::metadata(path.to_owned(), names)) {
        let Some(data) = data else {
            continue;
        };

        entries.set_kind(id, data.kind);
        entries.set_metadata(id, data.size, data.modified);

        if !data.kind.is_directory() {
            continue;
        }

        match sizing.known.get(&name) {
            Some(&(bytes, modified)) if modified == data.modified => {
                entries.set_directory_size(id, Some(bytes));
            }
            _ => folders.push((id, name)),
        }
    }

    for (id, name) in folders {
        if sizing.stop.load(Ordering::Relaxed) {
            break;
        }

        let bytes = Usage::directory_bytes(path.join(&name), &sizing.stop);

        if !sizing.stop.load(Ordering::Relaxed) {
            entries.set_directory_size(id, bytes);
        }
    }

    Ok(entries)
}
