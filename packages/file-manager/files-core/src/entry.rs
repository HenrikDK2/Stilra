use std::{cmp::Ordering, collections::BTreeSet, ffi::OsStr, os::unix::ffi::OsStrExt};

use stilra_os::filename::{Filter, natural_cmp};

mod selection;
mod size;

const COMPACT_THRESHOLD: usize = 1024 * 1024;
const UNKNOWN_SIZE: u64 = u64::MAX;
const UNKNOWN_TIME: i64 = i64::MIN;

/// File type reported by the listing in directory order.
///
/// ```text
/// use files_core::Kind;
/// assert!(Kind::Directory.is_directory());
/// ```
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Kind {
    Directory,
    File,
    Link,
    Other,
}

impl Kind {
    pub fn is_directory(self) -> bool {
        self == Self::Directory
    }
}

/// Column used for the sort order.
///
/// ```text
/// let order = files_core::Sort { column: files_core::Column::Size, ..Default::default() };
/// assert!(!order.descending);
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Column {
    #[default]
    Name,
    Size,
    Modified,
    Type,
}

/// Listing order. Folder grouping is independent of the column direction.
///
/// ```text
/// assert!(files_core::Sort::default().folders_first);
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Sort {
    pub column: Column,
    pub descending: bool,
    pub folders_first: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            column: Column::Name,
            descending: false,
            folders_first: true,
        }
    }
}

/// Identity of one entry in a listing. Removed IDs are invalid.
///
/// ```text
/// use files_core::{Entries, Kind};
/// let mut entries = Entries::default();
/// let id = entries.push("Notes".as_ref(), Kind::Directory).unwrap();
/// assert_eq!(entries.name(id).unwrap(), "Notes");
/// ```
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct EntryId(u32);

/// Fixed-size entry with a byte range in the listing's name arena.
struct Entry {
    size: u64,
    modified: i64,
    start: u32,
    length: u32,
    kind: Kind,
    directory_measured: bool,
}

const _: () = assert!(size_of::<Entry>() <= 40);

/// One directory listing. Names retain their original bytes for filesystem calls.
/// Build with `push`, then configure the visible view before drawing.
///
/// ```text
/// use files_core::{Entries, Kind, Sort};
/// let mut entries = Entries::default();
/// entries.push(".hidden".as_ref(), Kind::File);
/// let directory = entries.push("Documents".as_ref(), Kind::Directory).unwrap();
/// entries.view(Sort::default(), false, "doc");
/// assert_eq!(entries.visible(), &[directory]);
/// ```
#[derive(Default)]
pub struct Entries {
    entries: Vec<Entry>,
    names: Vec<u8>,
    ordered: Vec<EntryId>,
    by_name: Vec<EntryId>,
    visible: Vec<EntryId>,
    selected: BTreeSet<EntryId>,
    live: usize,
    dead_bytes: usize,
    sort: Option<Sort>,
    names_indexed: bool,
}

impl Entries {
    pub fn push(&mut self, name: &OsStr, kind: Kind) -> Option<EntryId> {
        let length = u32::try_from(name.len())
            .ok()
            .filter(|length| *length > 0)?;
        let start = u32::try_from(self.names.len()).ok()?;
        start.checked_add(length)?;
        let id = EntryId(u32::try_from(self.entries.len()).ok()?);

        self.names.extend_from_slice(name.as_bytes());
        self.entries.push(Entry {
            size: UNKNOWN_SIZE,
            modified: UNKNOWN_TIME,
            start,
            length,
            kind,
            directory_measured: false,
        });

        if let Some(sort) = self.sort {
            let entries = &self.entries;
            let names = &self.names;
            let entry = &entries[id.0 as usize];
            let index = self.ordered.partition_point(|other| {
                entries[other.0 as usize]
                    .compare(entry, names, sort)
                    .is_lt()
            });
            self.ordered.insert(index, id);
        }

        if self.names_indexed {
            let index = self.name_index(name).unwrap_or_else(|index| index);
            self.by_name.insert(index, id);
        }

        self.live += 1;

        Some(id)
    }

    fn get(&self, id: EntryId) -> Option<&Entry> {
        self.entries
            .get(id.0 as usize)
            .filter(|entry| entry.length > 0)
    }

    pub fn name(&self, id: EntryId) -> Option<&OsStr> {
        self.get(id).map(|entry| entry.name(&self.names))
    }

    pub fn kind(&self, id: EntryId) -> Option<Kind> {
        self.get(id).map(|entry| entry.kind)
    }

    pub fn all(&self) -> impl Iterator<Item = EntryId> + '_ {
        self.indexed_from(0).map(|(_, id)| id)
    }

    /// Visits live entries from an insertion index, skipping removed entries.
    pub fn indexed_from(&self, start: usize) -> impl Iterator<Item = (usize, EntryId)> + '_ {
        self.entries
            .get(start..)
            .unwrap_or_default()
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.length > 0)
            .map(move |(offset, _)| {
                let index = start + offset;
                (index, EntryId(index as u32))
            })
    }

    fn name_index(&self, name: &OsStr) -> Result<usize, usize> {
        self.by_name
            .binary_search_by(|id| self.entries[id.0 as usize].name(&self.names).cmp(name))
    }

    /// Looks up an exact native filename after the listing has been indexed by `view`.
    pub fn find(&self, name: &OsStr) -> Option<EntryId> {
        self.name_index(name).ok().map(|index| self.by_name[index])
    }

    pub fn len(&self) -> usize {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Applies metadata for a record whose ID still belongs to this listing.
    pub fn set_metadata(&mut self, id: EntryId, size: u64, modified: Option<i64>) {
        let Some(entry) = self.entries.get_mut(id.0 as usize) else {
            return;
        };

        let modified = modified.unwrap_or(UNKNOWN_TIME);

        let size = if entry.kind.is_directory() {
            entry.size
        } else {
            size
        };

        // Unchanged data keeps the cached order, so refreshes skip the full sort.
        if (entry.size, entry.modified) == (size, modified) {
            return;
        }

        (entry.size, entry.modified) = (size, modified);

        if self
            .sort
            .is_some_and(|sort| matches!(sort.column, Column::Size | Column::Modified))
        {
            self.sort = None;
        }
    }

    pub fn set_kind(&mut self, id: EntryId, kind: Kind) {
        if let Some(entry) = self.entries.get_mut(id.0 as usize)
            && entry.length > 0
            && entry.kind != kind
        {
            entry.kind = kind;
            entry.size = UNKNOWN_SIZE;
            entry.directory_measured = false;
            self.sort = None;
        }
    }

    pub fn size(&self, id: EntryId) -> Option<u64> {
        self.get(id)
            .map(|entry| entry.size)
            .filter(|&value| value != UNKNOWN_SIZE)
    }

    pub fn modified(&self, id: EntryId) -> Option<i64> {
        self.get(id)
            .map(|entry| entry.modified)
            .filter(|&value| value != UNKNOWN_TIME)
    }

    pub fn remove(&mut self, id: EntryId) {
        self.by_name.retain(|&indexed| indexed != id);
        let Some(entry) = self
            .entries
            .get_mut(id.0 as usize)
            .filter(|entry| entry.length > 0)
        else {
            return;
        };
        self.dead_bytes += std::mem::take(&mut entry.length) as usize;
        self.live -= 1;
        self.selected.remove(&id);
        self.ordered.retain(|&ordered| ordered != id);

        if let Some(index) = self.visible.iter().position(|&visible| visible == id) {
            self.visible.remove(index);
        }

        if self.dead_bytes > COMPACT_THRESHOLD || self.dead_bytes > self.names.len() / 2 {
            self.compact();
        }
    }

    fn compact(&mut self) {
        let mut names = Vec::with_capacity(self.names.len() - self.dead_bytes);

        for entry in self.entries.iter_mut().filter(|entry| entry.length > 0) {
            let start = names.len() as u32;
            names.extend_from_slice(entry.name(&self.names).as_bytes());
            entry.start = start;
        }

        self.names = names;
        self.dead_bytes = 0;
    }

    pub fn view(&mut self, sort: Sort, hidden: bool, query: &str) {
        let filter = Filter::new(query);
        let names = &self.names;
        let entries = &self.entries;

        if !self.names_indexed {
            self.by_name.extend(
                entries.iter().enumerate().filter_map(|(index, entry)| {
                    (entry.length > 0).then_some(EntryId(index as u32))
                }),
            );
            self.by_name.sort_unstable_by(|left, right| {
                entries[left.0 as usize]
                    .name(names)
                    .cmp(entries[right.0 as usize].name(names))
            });
            self.names_indexed = true;
        }

        if self.sort != Some(sort) {
            let compare = |left: &EntryId, right: &EntryId| {
                entries[left.0 as usize].compare(&entries[right.0 as usize], names, sort)
            };
            // Byte order already matches many numbered series. Verify natural
            // order first, preserving the original sort for ties or mismatches.
            if sort.column == Column::Name
                && self
                    .by_name
                    .is_sorted_by(|left, right| compare(left, right).is_lt())
            {
                self.ordered.clone_from(&self.by_name);
            } else {
                self.ordered.clear();
                self.ordered
                    .extend(entries.iter().enumerate().filter_map(|(index, entry)| {
                        (entry.length > 0).then_some(EntryId(index as u32))
                    }));
                self.ordered.sort_unstable_by(compare);
            }
            self.sort = Some(sort);
        }

        self.visible.clear();
        self.visible.extend(
            self.ordered
                .iter()
                .copied()
                .filter(|id| entries[id.0 as usize].matches(names, hidden, &filter)),
        );
    }

    pub fn visible(&self) -> &[EntryId] {
        &self.visible
    }

    pub fn retain_folders(&mut self) {
        self.visible
            .retain(|id| self.entries[id.0 as usize].kind.is_directory());
    }

    pub fn retain_visible(&mut self, mut retain: impl FnMut(&OsStr, Kind) -> bool) {
        self.visible.retain(|id| {
            let entry = &self.entries[id.0 as usize];
            retain(entry.name(&self.names), entry.kind)
        });
    }
}

impl Entry {
    fn name<'a>(&self, names: &'a [u8]) -> &'a OsStr {
        OsStr::from_bytes(&names[self.start as usize..(self.start + self.length) as usize])
    }

    fn matches(&self, names: &[u8], hidden: bool, filter: &Filter) -> bool {
        let name = self.name(names);
        (hidden || !name.as_bytes().starts_with(b".")) && filter.matches(name)
    }

    fn compare(&self, other: &Self, names: &[u8], sort: Sort) -> Ordering {
        if sort.folders_first && self.kind.is_directory() != other.kind.is_directory() {
            return other.kind.is_directory().cmp(&self.kind.is_directory());
        }

        if sort.column == Column::Size {
            let pending = (self.size == UNKNOWN_SIZE).cmp(&(other.size == UNKNOWN_SIZE));

            if pending != Ordering::Equal {
                return pending;
            }
        }

        let name = || natural_cmp(self.name(names), other.name(names));

        let order = match sort.column {
            Column::Name => Ordering::Equal,
            Column::Size => self
                .size
                .cmp(&other.size)
                .then_with(name)
                .then_with(|| self.name(names).cmp(other.name(names))),
            Column::Modified => self.modified.cmp(&other.modified),
            Column::Type => self.kind.cmp(&other.kind),
        }
        .then_with(name);

        if sort.descending {
            order.reverse()
        } else {
            order
        }
    }
}
