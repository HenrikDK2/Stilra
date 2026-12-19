use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use stilra_os::file_uri::encode_path;

/// Linux NAME_MAX in bytes.
const NAME_MAX: usize = 255;

/// Generates the original path followed by numbered alternatives beside it.
/// The caller must reserve a candidate atomically.
pub fn conflict_names(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let stem = path.file_stem();
    let extension = path.extension();
    let alternatives = stem.into_iter().flat_map(move |stem| {
        (1..=u32::MAX).map(move |index| parent.join(numbered_name(stem, extension, index)))
    });

    std::iter::once(path.to_owned()).chain(alternatives)
}

fn numbered_name(stem: &OsStr, extension: Option<&OsStr>, index: u32) -> OsString {
    let suffix = format!(" ({index})");
    let ext_bytes = extension.map_or(0, |ext| 1 + ext.as_bytes().len());
    let mut name = OsString::new();

    if suffix.len() + ext_bytes <= NAME_MAX {
        let max_stem = NAME_MAX - suffix.len() - ext_bytes;
        name.push(truncate_os(stem, max_stem));
        name.push(&suffix);
        if let Some(extension) = extension {
            name.push(".");
            name.push(extension);
        }
    } else {
        let max_stem = NAME_MAX.saturating_sub(suffix.len());
        name.push(truncate_os(stem, max_stem));
        name.push(&suffix);
    }

    name
}

fn truncate_os(value: &OsStr, max_bytes: usize) -> &OsStr {
    let bytes = value.as_bytes();
    if bytes.len() <= max_bytes {
        return value;
    }
    if let Some(text) = value.to_str() {
        let mut end = max_bytes;
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        OsStr::new(&text[..end])
    } else {
        OsStr::from_bytes(&bytes[..max_bytes])
    }
}

/// Serializes a Trash info record. The caller supplies the deletion date as local ISO time.
pub fn trash_info(path: &Path, deletion_date: &str) -> String {
    format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        encode_path(path),
        deletion_date
    )
}

#[cfg(test)]
mod tests {
    use super::{NAME_MAX, conflict_names};
    use std::{os::unix::ffi::OsStrExt, path::Path};

    #[test]
    fn conflict_names_cap_252_to_255_byte_filenames_within_name_max() {
        for len in 252..=255 {
            let name = format!("{}.txt", "a".repeat(len - 4));
            let path = Path::new("/tmp").join(&name);
            let candidate = conflict_names(&path).nth(1).unwrap();
            let file_name = candidate.file_name().unwrap();
            assert!(file_name.as_bytes().len() <= NAME_MAX, "len={len}");
            assert!(file_name.to_str().unwrap().ends_with(" (1).txt"));
        }

        let utf8 = format!("{}.md", "é".repeat(126));
        let path = Path::new("/tmp").join(&utf8);
        let candidate = conflict_names(&path).nth(1).unwrap();
        let file_name = candidate.file_name().unwrap();
        assert!(file_name.as_bytes().len() <= NAME_MAX);
        assert!(file_name.to_str().is_some());
    }
}
