use std::{collections::HashMap, ffi::OsString, io, path::Path};

use files_core::Entries;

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
    let mut entries = super::list(path)?;
    // `find` needs the name index that only `view` builds, so pair rows by position.
    let (ids, names): (Vec<_>, Vec<OsString>) = entries
        .all()
        .filter_map(|id| Some((id, entries.name(id)?.to_owned())))
        .unzip();

    for (id, (name, data)) in ids.into_iter().zip(super::metadata(path.to_owned(), names)) {
        let Some(data) = data else {
            continue;
        };

        entries.set_kind(id, data.kind);
        entries.set_metadata(id, data.size, data.modified);

        if let Some(&(bytes, modified)) = sizing.known.get(&name)
            && data.kind.is_directory()
            && modified == data.modified
        {
            entries.set_directory_size(id, Some(bytes));
        }
    }

    Ok(entries)
}
