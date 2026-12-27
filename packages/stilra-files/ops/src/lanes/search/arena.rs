//! Compact flat-buffer arena for cached search entry names, folded text, and `.desktop` metadata.

use std::{
    ffi::{OsStr, OsString},
    ops::Range,
    os::unix::ffi::OsStrExt,
};

use stilra_desktop_search::path_search::EntryKind;

use super::desktop::{DesktopMeta, MAX_DESKTOP_FILES};

const NO_DESKTOP: u32 = u32::MAX;

pub(super) struct CachedEntry {
    name_start: u32,
    folded_start: u32,
    name_len: u16,
    folded_len: u16,
    pub(super) letters: u32,
    desktop: u32,
    pub(super) kind: EntryKind,
}

struct WideEntry {
    native: OsString,
    folded: String,
}

#[derive(Default)]
pub(super) struct EntryArena {
    entries: Vec<CachedEntry>,
    name_bytes: Vec<u8>,
    folded_text: String,
    wide: Vec<WideEntry>,
    desktop_apps: Vec<DesktopMeta>,
}

impl EntryArena {
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn can_accept_desktop(&self) -> bool {
        self.desktop_apps.len() < MAX_DESKTOP_FILES
    }

    pub(super) fn slice(&self, range: Range<usize>) -> &[CachedEntry] {
        &self.entries[range]
    }

    pub(super) fn push(
        &mut self,
        name: &OsStr,
        folded: &str,
        name_letters: u32,
        kind: EntryKind,
        desktop_meta: Option<DesktopMeta>,
    ) {
        let desktop = match desktop_meta {
            Some(meta) => {
                let idx = self.desktop_apps.len() as u32;
                self.desktop_apps.push(meta);
                idx
            }
            None => NO_DESKTOP,
        };

        let name_start = self.name_bytes.len();
        let folded_start = self.folded_text.len();
        let compact = (|| {
            Some(CachedEntry {
                name_start: name_start.try_into().ok()?,
                folded_start: folded_start.try_into().ok()?,
                name_len: u16::try_from(name.len()).ok().filter(|len| *len != 0)?,
                folded_len: u16::try_from(folded.len()).ok()?,
                letters: name_letters,
                desktop,
                kind,
            })
        })();

        if let Some(entry) = compact {
            self.name_bytes.extend_from_slice(name.as_bytes());
            self.folded_text.push_str(folded);
            self.entries.push(entry);
            return;
        }

        let wide_index = self.wide.len() as u64;
        self.wide.push(WideEntry {
            native: name.to_owned(),
            folded: folded.to_owned(),
        });
        self.entries.push(CachedEntry {
            name_start: wide_index as u32,
            folded_start: (wide_index >> u32::BITS) as u32,
            name_len: 0,
            folded_len: 0,
            letters: name_letters,
            desktop,
            kind,
        });
    }

    fn wide_of(&self, entry: &CachedEntry) -> &WideEntry {
        let idx = u64::from(entry.name_start) | (u64::from(entry.folded_start) << u32::BITS);
        &self.wide[idx as usize]
    }

    pub(super) fn original<'a>(&'a self, entry: &CachedEntry) -> &'a OsStr {
        if entry.name_len == 0 {
            return &self.wide_of(entry).native;
        }

        let start = entry.name_start as usize;
        OsStr::from_bytes(&self.name_bytes[start..][..usize::from(entry.name_len)])
    }

    pub(super) fn folded<'a>(&'a self, entry: &CachedEntry) -> &'a str {
        if entry.name_len == 0 {
            return &self.wide_of(entry).folded;
        }

        let start = entry.folded_start as usize;
        &self.folded_text[start..][..usize::from(entry.folded_len)]
    }

    pub(super) fn desktop(&self, entry: &CachedEntry) -> Option<&DesktopMeta> {
        (entry.desktop != NO_DESKTOP)
            .then(|| self.desktop_apps.get(entry.desktop as usize))
            .flatten()
    }
}
