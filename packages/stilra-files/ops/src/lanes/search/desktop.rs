//! Bounded, no-execution `.desktop` metadata reading for Files recursive search.

use std::{ffi::OsStr, io::Read, os::unix::ffi::OsStrExt};

use stilra_desktop_entries::{DesktopEntry, Locale};
use stilra_desktop_search::path_search::{DesktopFields, DirReader, letters};
use stilra_os_files::filename::fold_for_search;

/// Maximum bytes read from a single `.desktop` file during search indexing.
pub(super) const MAX_DESKTOP_BYTES: u64 = 128 * 1024;
/// Maximum `.desktop` files parsed per cached search walk.
pub(super) const MAX_DESKTOP_FILES: usize = 4096;

pub(super) struct DesktopMeta {
    pub(super) name_original: String,
    pub(super) name_folded: String,
    pub(super) id_folded: String,
    pub(super) generic_original: Option<String>,
    pub(super) generic_folded: Option<String>,
    pub(super) keywords_folded: Vec<String>,
    pub(super) letters: u32,
}

impl DesktopMeta {
    pub(super) fn fields(&self) -> DesktopFields<'_> {
        DesktopFields {
            name_folded: &self.name_folded,
            name_original: &self.name_original,
            id_folded: &self.id_folded,
            generic_folded: self.generic_folded.as_deref(),
            generic_original: self.generic_original.as_deref(),
            keywords_folded: &self.keywords_folded,
        }
    }
}

pub(super) fn is_desktop_file(name: &OsStr) -> bool {
    name.as_bytes().ends_with(b".desktop")
}

/// Safely read and parse a regular `.desktop` file inside `dir` using `O_NOFOLLOW` and a strict
/// byte cap. Never follows symlinks, never blocks on FIFOs, and never executes commands.
pub(super) fn read_metadata(dir: &DirReader, name: &OsStr, locale: &Locale) -> Option<DesktopMeta> {
    let id = name.to_str()?.strip_suffix(".desktop")?;
    if id.is_empty() {
        return None;
    }

    let file = dir.open_regular(name).ok()?;
    if file.metadata().ok()?.len() > MAX_DESKTOP_BYTES {
        return None;
    }

    let mut bytes = Vec::new();
    let read = file
        .take(MAX_DESKTOP_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()? as u64;
    if read > MAX_DESKTOP_BYTES {
        return None;
    }

    let text = std::str::from_utf8(&bytes).ok()?;
    let entry = DesktopEntry::parse(id, text, locale)?;
    if entry.hidden {
        return None;
    }

    Some(from_entry(entry))
}

fn from_entry(entry: DesktopEntry) -> DesktopMeta {
    let name_folded = fold_for_search(&entry.name);
    let id_folded = fold_for_search(&entry.id);
    let generic_original = entry.generic_name().map(str::to_owned);
    let generic_folded = generic_original.as_deref().map(fold_for_search);
    let keywords_folded: Vec<String> = entry
        .keywords()
        .iter()
        .map(|kw| fold_for_search(kw))
        .collect();
    let mut mask = letters(&name_folded) | letters(&id_folded);
    if let Some(generic) = &generic_folded {
        mask |= letters(generic);
    }

    for keyword in &keywords_folded {
        mask |= letters(keyword);
    }

    DesktopMeta {
        name_original: entry.name,
        name_folded,
        id_folded,
        generic_original,
        generic_folded,
        keywords_folded,
        letters: mask,
    }
}
