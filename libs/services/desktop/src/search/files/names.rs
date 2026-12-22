//! The basenames of an index in shared buffers, so that a name costs no allocation.

use std::{ffi::OsStr, ops::Range, os::unix::ffi::OsStrExt, sync::Arc};

use crate::search::typo;

/// Every name of an index, in index order.
#[derive(Default)]
pub(super) struct Names {
    /// The persisted index this one started from. Names in it are used in place.
    stored: Arc<Vec<u8>>,
    /// Names read from the disk.
    read: Vec<u8>,
    /// What a query is compared with: every name in lowercase.
    folded: String,
    names: Vec<Name>,
}

struct Name {
    /// Counts through `stored` and on through `read`.
    start: u32,
    folded: u32,
    len: u16,
    folded_len: u16,
    letters: u32,
    is_directory: bool,
}

impl Name {
    /// The name `text`, which lies at `start`. `None` past 4 GiB of names, more than a disk
    /// lists.
    fn new(text: &[u8], start: usize, is_directory: bool, folded: &mut String) -> Option<Self> {
        let at = folded.len();
        folded.push_str(&String::from_utf8_lossy(text));

        if text.is_ascii() {
            folded[at..].make_ascii_lowercase();
        } else {
            let lowercase = folded[at..].to_lowercase();
            folded.truncate(at);
            folded.push_str(&lowercase);
        }

        Some(Self {
            start: start.try_into().ok()?,
            folded: at.try_into().ok()?,
            len: text.len().try_into().ok()?,
            folded_len: (folded.len() - at).try_into().ok()?,
            letters: typo::letters(&folded[at..]),
            is_directory,
        })
    }
}

impl Names {
    /// Room for `count` names, most of them in `stored`.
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

    /// Add a name read from the disk. `None` when there are too many to keep it.
    pub(super) fn push(&mut self, name: &OsStr, is_directory: bool) -> Option<Listed<'_>> {
        let start = self.stored.len() + self.read.len();
        self.read.extend_from_slice(name.as_bytes());
        let name = Name::new(name.as_bytes(), start, is_directory, &mut self.folded)?;
        self.names.push(name);

        self.last()
    }

    /// Like [`Self::push`], for the name at `place` of the persisted index.
    pub(super) fn push_stored(
        &mut self,
        place: Range<usize>,
        is_directory: bool,
    ) -> Option<Listed<'_>> {
        let start = place.start;
        let name = Name::new(&self.stored[place], start, is_directory, &mut self.folded)?;
        self.names.push(name);

        self.last()
    }

    fn last(&self) -> Option<Listed<'_>> {
        self.names.last().map(|name| Listed { name, all: self })
    }

    /// The names in `range` of the index.
    pub(super) fn range(&self, range: Range<usize>) -> impl ExactSizeIterator<Item = Listed<'_>> {
        self.names[range]
            .iter()
            .map(|name| Listed { name, all: self })
    }
}

/// One name of an index.
#[derive(Clone, Copy)]
pub(super) struct Listed<'a> {
    name: &'a Name,
    all: &'a Names,
}

impl<'a> Listed<'a> {
    pub(super) fn original(self) -> &'a OsStr {
        let (start, len) = (self.name.start as usize, usize::from(self.name.len));

        OsStr::from_bytes(match start.checked_sub(self.all.stored.len()) {
            Some(start) => &self.all.read[start..][..len],
            None => &self.all.stored[start..][..len],
        })
    }

    /// What a query is compared with: the name in lowercase.
    pub(super) fn searched(self) -> &'a str {
        let (start, len) = (self.name.folded as usize, self.name.folded_len);

        &self.all.folded[start..][..usize::from(len)]
    }

    /// The characters of [`Self::searched`], as [`typo::letters`] counts them.
    pub(super) fn letters(self) -> u32 {
        self.name.letters
    }

    pub(super) fn is_directory(self) -> bool {
        self.name.is_directory
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_and_read_names_come_back_with_their_lowercase_text() {
        let stored = b"..plain.txt..Upper.TXT..".to_vec();
        let mut names = Names::over(Arc::new(stored), 2);
        names.push_stored(2..11, false);
        names.push_stored(13..22, true);
        let invalid = OsStr::from_bytes(b"\xffA");
        for name in ["new.txt", "New", "ÉCOLE"] {
            names.push(OsStr::new(name), false);
        }
        names.push(invalid, false);

        let expected = [
            ("plain.txt", "plain.txt", false),
            ("Upper.TXT", "upper.txt", true),
            ("new.txt", "new.txt", false),
            ("New", "new", false),
            ("ÉCOLE", "école", false),
        ];
        assert_eq!(names.len(), expected.len() + 1);
        let mut listed = names.range(0..names.len());
        for (name, (original, searched, is_directory)) in listed.by_ref().zip(expected) {
            assert_eq!(name.original(), original);
            assert_eq!(name.searched(), searched);
            assert_eq!(name.is_directory(), is_directory);
            assert_eq!(name.letters(), typo::letters(searched));
        }
        let last = names.range(expected.len()..names.len()).next().unwrap();
        assert_eq!(last.original(), invalid);
        assert_eq!(last.searched(), "\u{fffd}a");
        assert!(size_of::<Name>() <= 20);
    }
}
