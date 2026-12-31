use std::{
    collections::{BTreeSet, HashMap},
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::PathBuf,
};

mod search;
pub use search::SearchRow;

mod selection;
mod size;
mod storage;
mod view;

use storage::RecordIndex;

#[cfg(test)]
mod reclaim_tests;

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

/// Insertion identity of one entry in a listing. Removed IDs are never reused,
/// even when their metadata storage is reclaimed.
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
    id: EntryId,
    start: u32,
    length: u32,
    kind: Kind,
    directory_measured: bool,
    from_search: bool,
}

const _: () = assert!(size_of::<Entry>() <= 32);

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
    ordered: Vec<RecordIndex>,
    by_name: Vec<RecordIndex>,
    visible: Vec<EntryId>,
    selected: BTreeSet<EntryId>,
    live: usize,
    dead_bytes: usize,
    next_id: u64,
    sort: Option<Sort>,
    names_indexed: bool,
    search_paths: HashMap<EntryId, PathBuf>,
    search_order: Vec<EntryId>,
    /// In-flight running directory byte totals shown in place without mutating sort keys.
    progressive_sizes: Vec<(EntryId, u64)>,
}

impl Entries {
    pub fn push(&mut self, name: &OsStr, kind: Kind) -> Option<EntryId> {
        let length = u32::try_from(name.len())
            .ok()
            .filter(|length| *length > 0)?;
        let start = u32::try_from(self.names.len()).ok()?;
        start.checked_add(length)?;
        let id = EntryId(u32::try_from(self.next_id).ok()?);
        let record = RecordIndex(u32::try_from(self.entries.len()).ok()?);
        self.next_id += 1;

        self.names.extend_from_slice(name.as_bytes());
        self.entries.push(Entry {
            size: UNKNOWN_SIZE,
            modified: UNKNOWN_TIME,
            id,
            start,
            length,
            kind,
            directory_measured: false,
            from_search: false,
        });

        if let Some(sort) = self.sort {
            let entries = &self.entries;
            let names = &self.names;
            let entry = &entries[record.0 as usize];
            let index = self.ordered.partition_point(|other| {
                entries[other.0 as usize]
                    .compare(entry, names, sort)
                    .is_lt()
            });
            self.ordered.insert(index, record);
        }

        if self.names_indexed {
            let index = self.name_index(name).unwrap_or_else(|index| index);
            self.by_name.insert(index, record);
        }

        self.live += 1;

        Some(id)
    }

    fn get(&self, id: EntryId) -> Option<&Entry> {
        id.position(&self.entries).map(|index| &self.entries[index])
    }

    pub fn name(&self, id: EntryId) -> Option<&OsStr> {
        if let Some(path) = self.search_path(id) {
            return path.file_name();
        }

        self.get(id)
            .filter(|entry| !entry.from_search)
            .map(|entry| entry.name(&self.names))
    }

    pub fn kind(&self, id: EntryId) -> Option<Kind> {
        self.get(id).map(|entry| entry.kind)
    }

    pub fn all(&self) -> impl Iterator<Item = EntryId> + '_ {
        self.indexed_from(0).map(|(_, id)| id)
    }

    /// Visits live entries from an insertion index, skipping removed entries.
    /// A saved index remains valid when earlier metadata records are reclaimed.
    pub fn indexed_from(&self, start: usize) -> impl Iterator<Item = (usize, EntryId)> + '_ {
        let first = self
            .entries
            .partition_point(|entry| (entry.id.0 as usize) < start);
        self.entries[first..]
            .iter()
            .filter(|entry| entry.length > 0)
            .map(|entry| (entry.id.0 as usize, entry.id))
    }

    fn name_index(&self, name: &OsStr) -> Result<usize, usize> {
        self.by_name
            .binary_search_by(|index| self.entries[index.0 as usize].name(&self.names).cmp(name))
    }

    /// Looks up an exact native filename after the listing has been indexed by `view`.
    pub fn find(&self, name: &OsStr) -> Option<EntryId> {
        self.name_index(name)
            .ok()
            .map(|index| self.entries[self.by_name[index].0 as usize].id)
    }

    pub fn len(&self) -> usize {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Applies metadata for a record whose ID still belongs to this listing.
    pub fn set_metadata(&mut self, id: EntryId, size: u64, modified: Option<i64>) {
        let Some(index) = id.position(&self.entries) else {
            return;
        };
        let entry = &mut self.entries[index];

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
        if let Some(index) = id.position(&self.entries)
            && self.entries[index].kind != kind
        {
            self.clear_directory_size_progress(id);
            let entry = &mut self.entries[index];
            entry.kind = kind;
            entry.size = UNKNOWN_SIZE;
            entry.directory_measured = false;
            self.sort = None;
        }
    }

    pub fn modified(&self, id: EntryId) -> Option<i64> {
        self.get(id)
            .map(|entry| entry.modified)
            .filter(|&value| value != UNKNOWN_TIME)
    }

    pub fn remove(&mut self, id: EntryId) {
        let Some(index) = id.position(&self.entries) else {
            return;
        };

        self.clear_directory_size_progress(id);
        let record = RecordIndex(index as u32);
        // A record occurs at most once in each index, even for duplicate names.
        if let Some(slot) = self.by_name.iter().position(|&item| item == record) {
            self.by_name.remove(slot);
        }
        let entry = &mut self.entries[index];
        let length = std::mem::take(&mut entry.length);
        if entry.from_search {
            self.search_paths.remove(&id);
            self.search_order.retain(|&other| other != id);
        } else {
            self.dead_bytes += length as usize;
        }

        self.live -= 1;
        self.selected.remove(&id);
        if let Some(slot) = self.ordered.iter().position(|&item| item == record) {
            self.ordered.remove(slot);
        }

        if let Some(index) = self.visible.iter().position(|&visible| visible == id) {
            self.visible.remove(index);
        }

        self.reclaim_names();
    }

    /// Removes many entries in one pass over each index instead of one pass per entry.
    pub fn remove_all(&mut self, ids: &[EntryId]) {
        /// Up to here, single removals touch less memory than rebuilding the indexes.
        const FEW: usize = 8;

        if ids.len() <= FEW {
            for &id in ids {
                self.remove(id);
            }
            return;
        }

        for &id in ids {
            let Some(index) = id.position(&self.entries) else {
                continue;
            };

            let entry = &mut self.entries[index];
            let length = std::mem::take(&mut entry.length);
            if entry.from_search {
                self.search_paths.remove(&id);
            } else {
                self.dead_bytes += length as usize;
            }

            self.live -= 1;
            self.selected.remove(&id);
        }

        let entries = &self.entries;
        let live = |record: &RecordIndex| entries[record.0 as usize].length > 0;
        self.by_name.retain(live);
        self.ordered.retain(live);
        self.visible.retain(|id| id.position(entries).is_some());
        self.search_order
            .retain(|id| id.position(entries).is_some());
        self.reclaim_names();
    }

    fn reclaim_names(&mut self) {
        if self.reclaim_records()
            || self.dead_bytes > COMPACT_THRESHOLD
            || self.dead_bytes > self.names.len() / 2
        {
            self.compact();
        }
    }

    fn compact(&mut self) {
        // Entries and names are both in insertion order, even after record
        // reclamation. Earlier destinations never overwrite unread names.
        let mut next = 0;
        for entry in self
            .entries
            .iter_mut()
            .filter(|entry| entry.length > 0 && !entry.from_search)
        {
            let start = entry.start as usize;
            let length = entry.length as usize;
            if start != next {
                self.names.copy_within(start..start + length, next);
                entry.start = next as u32;
            }
            next += length;
        }

        self.names.truncate(next);
        self.names.shrink_to_fit();
        self.dead_bytes = 0;
    }
}

impl Entry {
    fn name<'a>(&self, names: &'a [u8]) -> &'a OsStr {
        OsStr::from_bytes(&names[self.start as usize..(self.start + self.length) as usize])
    }
}
