use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use stilra_os::file_uri::encode_path;

/// Generates the original path followed by numbered alternatives beside it.
/// The caller must reserve a candidate atomically.
pub fn conflict_names(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let stem = path.file_stem();
    let extension = path.extension();
    let alternatives = stem.into_iter().flat_map(move |stem| {
        (1..=u32::MAX).map(move |index| {
            let mut name = OsString::from(stem);
            name.push(format!(" ({index})"));

            if let Some(extension) = extension {
                name.push(".");
                name.push(extension);
            }

            parent.join(name)
        })
    });

    std::iter::once(path.to_owned()).chain(alternatives)
}

/// Serializes a Trash info record. The caller supplies the deletion date as local ISO time.
pub fn trash_info(path: &Path, deletion_date: &str) -> String {
    format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        encode_path(path),
        deletion_date
    )
}
