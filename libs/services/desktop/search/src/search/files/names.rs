//! Compact basenames for Seek's warm index, with native names for oversized offsets.

use std::{
    ffi::{OsStr, OsString},
    ops::Range,
    os::unix::ffi::OsStrExt,
    sync::Arc,
};

use crate::path_search::{EntryKind, letters};

#[derive(Default)]
pub(super) struct Names {
    stored: Arc<Vec<u8>>,
    read: Vec<u8>,
    folded: String,
    names: Vec<Name>,
    wide: Vec<Wide>,
}

struct Name {
    start: u32,
    folded: u32,
    len: u16,
    folded_len: u16,
    letters: u32,
    kind: EntryKind,
}

struct Wide {
    native: OsString,
    folded: String,
}

impl Name {
    fn new(
        text: &OsStr,
        start: usize,
        kind: EntryKind,
        folded: &mut String,
    ) -> (Self, Option<Wide>) {
        let at = folded.len();
        folded.push_str(&text.to_string_lossy());
        if text.is_ascii() {
            folded[at..].make_ascii_lowercase();
        } else {
            let normalized = crate::path_search::fold::fold(&folded[at..]);
            folded.truncate(at);
            folded.push_str(&normalized);
        }

        let letters = letters(&folded[at..]);
        let compact = || {
            Some(Self {
                start: start.try_into().ok()?,
                folded: at.try_into().ok()?,
                len: u16::try_from(text.len()).ok().filter(|len| *len != 0)?,
                folded_len: (folded.len() - at).try_into().ok()?,
                letters,
                kind,
            })
        };
        if let Some(name) = compact() {
            return (name, None);
        }

        let wide = Wide {
            native: text.to_owned(),
            folded: folded.split_off(at),
        };
        (
            Self {
                start: 0,
                folded: 0,
                len: 0,
                folded_len: 0,
                letters,
                kind,
            },
            Some(wide),
        )
    }
}

impl Names {
    pub(super) fn over(stored: Arc<Vec<u8>>, count: usize) -> Self {
        Self {
            stored,
            names: Vec::with_capacity(count),
            ..Self::default()
        }
    }

    pub(super) fn stored(&self) -> &Arc<Vec<u8>> {
        &self.stored
    }

    pub(super) fn len(&self) -> usize {
        self.names.len()
    }

    pub(super) fn push(&mut self, text: &OsStr, kind: EntryKind) -> Listed<'_> {
        let start = self.stored.len() + self.read.len();
        let (name, wide) = Name::new(text, start, kind, &mut self.folded);
        if wide.is_none() {
            self.read.extend_from_slice(text.as_bytes());
        }
        self.record(name, wide)
    }

    pub(super) fn push_stored(&mut self, place: Range<usize>, kind: EntryKind) -> Listed<'_> {
        let start = place.start;
        let native = OsStr::from_bytes(&self.stored[place]);
        let (name, wide) = Name::new(native, start, kind, &mut self.folded);
        self.record(name, wide)
    }

    fn record(&mut self, mut name: Name, wide: Option<Wide>) -> Listed<'_> {
        if let Some(wide) = wide {
            // A zero length tags the compact offset fields as one wide-name index.
            let index = self.wide.len() as u64;
            name.start = index as u32;
            name.folded = (index >> u32::BITS) as u32;
            self.wide.push(wide);
        }

        let index = self.names.len();
        self.names.push(name);
        Listed {
            name: &self.names[index],
            all: self,
        }
    }

    pub(super) fn range(&self, range: Range<usize>) -> impl ExactSizeIterator<Item = Listed<'_>> {
        self.names[range]
            .iter()
            .map(|name| Listed { name, all: self })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Listed<'a> {
    name: &'a Name,
    all: &'a Names,
}

impl<'a> Listed<'a> {
    fn wide(self) -> &'a Wide {
        let index = u64::from(self.name.start) | (u64::from(self.name.folded) << u32::BITS);
        &self.all.wide[index as usize]
    }

    pub(super) fn original(self) -> &'a OsStr {
        if self.name.len == 0 {
            return &self.wide().native;
        }
        let (start, len) = (self.name.start as usize, usize::from(self.name.len));
        OsStr::from_bytes(match start.checked_sub(self.all.stored.len()) {
            Some(start) => &self.all.read[start..][..len],
            None => &self.all.stored[start..][..len],
        })
    }

    pub(super) fn searched(self) -> &'a str {
        if self.name.len == 0 {
            return &self.wide().folded;
        }
        let (start, len) = (self.name.folded as usize, self.name.folded_len);
        &self.all.folded[start..][..usize::from(len)]
    }

    pub(super) fn letters(self) -> u32 {
        self.name.letters
    }

    pub(super) fn is_directory(self) -> bool {
        self.kind() == EntryKind::Directory
    }

    pub(super) fn kind(self) -> EntryKind {
        self.name.kind
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_and_read_names_come_back_with_their_lowercase_text() {
        let stored = b"..plain.txt..Upper.TXT..".to_vec();
        let mut names = Names::over(Arc::new(stored), 2);
        names.push_stored(2..11, EntryKind::File);
        names.push_stored(13..22, EntryKind::Directory);
        let invalid = OsStr::from_bytes(b"\xffA");
        for name in ["new.txt", "New", "ÉCOLE", "Café", "résumé"] {
            names.push(OsStr::new(name), EntryKind::File);
        }

        names.push(invalid, EntryKind::File);

        let expected = [
            ("plain.txt", "plain.txt", false),
            ("Upper.TXT", "upper.txt", true),
            ("new.txt", "new.txt", false),
            ("New", "new", false),
            ("ÉCOLE", "ecole", false),
            ("Café", "cafe", false),
            ("résumé", "resume", false),
        ];
        assert_eq!(names.len(), expected.len() + 1);
        let mut listed = names.range(0..names.len());
        for (name, (original, searched, is_directory)) in listed.by_ref().zip(expected) {
            assert_eq!(name.original(), original);
            assert_eq!(name.searched(), searched);
            assert_eq!(name.is_directory(), is_directory);
            assert_eq!(name.letters(), letters(searched));
        }
        let last = names.range(expected.len()..names.len()).next().unwrap();
        assert_eq!(last.original(), invalid);
        assert_eq!(last.searched(), "\u{fffd}a");
        assert!(size_of::<Name>() <= 20);
    }
}

#[test]
fn large_offsets_leave_a_searchable_native_name() {
    let native = OsStr::from_bytes(b"Report\xff");
    let (entry, wide) = Name::new(
        native,
        usize::try_from(u64::from(u32::MAX) + 1).unwrap(),
        EntryKind::Link,
        &mut String::new(),
    );
    let mut names = Names::default();
    names.record(entry, wide);
    assert_eq!(names.len(), 1);
    let listed = names.range(0..1).next().unwrap();
    assert_eq!(listed.original(), native);
    assert_eq!(listed.searched(), "report�");
    assert_eq!(listed.kind(), EntryKind::Link);
}
