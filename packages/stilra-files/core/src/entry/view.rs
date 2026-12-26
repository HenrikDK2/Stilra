use std::cmp::Ordering;

use super::storage::Row;
use super::*;
use stilra_os_files::filename::{Filter, natural_cmp};

impl Entries {
    pub fn view(&mut self, sort: Sort, hidden: bool, query: &str) {
        self.order(sort);
        let filter = Filter::new(query);
        let (names, entries) = (&self.names, &self.entries);

        self.visible.clear();
        self.visible.extend(self.ordered.iter().filter_map(|index| {
            let entry = index.entry(entries);
            entry.matches(names, hidden, &filter).then_some(entry.id)
        }));
    }

    /// Indexes and sorts the listing, the slow part of `view`. A worker that lists a folder
    /// calls this so the window only has to filter.
    ///
    /// ```text
    /// use files_core::{Entries, Kind, Sort};
    /// let mut entries = Entries::default();
    /// let note = entries.push("note".as_ref(), Kind::File).unwrap();
    /// entries.order(Sort::default());
    /// assert!(entries.visible().is_empty());
    /// assert_eq!(entries.find("note".as_ref()), Some(note));
    /// ```
    pub fn order(&mut self, sort: Sort) {
        let names = &self.names;
        let entries = &self.entries;

        let first_view = !self.names_indexed;
        if first_view {
            self.by_name
                .extend(entries.iter().enumerate().filter_map(|(index, entry)| {
                    (entry.length > 0).then_some(RecordIndex(index as u32))
                }));
            self.by_name.sort_unstable_by(|left, right| {
                left.entry(entries)
                    .name(names)
                    .cmp(right.entry(entries).name(names))
            });
            self.names_indexed = true;
        }

        if self.sort != Some(sort) {
            let compare = |left: &RecordIndex, right: &RecordIndex| {
                left.entry(entries)
                    .compare(right.entry(entries), names, sort)
            };
            // On first load or name sorts the byte index can already be in
            // the requested order. Require strict order so ties still use the
            // original sort. Never rescan on metadata updates.
            let expected = if sort.descending {
                Ordering::Greater
            } else {
                Ordering::Less
            };
            if (sort.column == Column::Name || first_view)
                && self
                    .by_name
                    .is_sorted_by(|left, right| compare(left, right) == expected)
            {
                self.ordered.clone_from(&self.by_name);
                if sort.descending {
                    self.ordered.reverse();
                }
            } else {
                self.ordered.clear();
                self.ordered
                    .extend(entries.iter().enumerate().filter_map(|(index, entry)| {
                        (entry.length > 0).then_some(RecordIndex(index as u32))
                    }));
                self.ordered.sort_unstable_by(compare);
            }
            self.sort = Some(sort);
        }
    }

    pub fn visible(&self) -> &[EntryId] {
        &self.visible
    }

    pub fn retain_folders(&mut self) {
        self.visible
            .retain(|id| id.entry(&self.entries).kind.is_directory());
    }

    pub fn retain_visible(&mut self, mut retain: impl FnMut(&OsStr, Kind) -> bool) {
        self.visible.retain(|id| {
            let entry = id.entry(&self.entries);
            retain(entry.name(&self.names), entry.kind)
        });
    }
}

impl Entry {
    fn matches(&self, names: &[u8], hidden: bool, filter: &Filter) -> bool {
        let name = self.name(names);
        (hidden || !name.as_bytes().starts_with(b".")) && filter.matches(name)
    }

    pub(super) fn compare(&self, other: &Self, names: &[u8], sort: Sort) -> Ordering {
        self.compare_names(other, self.name(names), other.name(names), sort)
    }

    pub(super) fn compare_names(
        &self,
        other: &Self,
        left: &OsStr,
        right: &OsStr,
        sort: Sort,
    ) -> Ordering {
        if sort.folders_first && self.kind.is_directory() != other.kind.is_directory() {
            return other.kind.is_directory().cmp(&self.kind.is_directory());
        }

        if sort.column == Column::Size {
            let pending = (self.size == UNKNOWN_SIZE).cmp(&(other.size == UNKNOWN_SIZE));

            if pending != Ordering::Equal {
                return pending;
            }
        }

        let name = || natural_cmp(left, right);

        let order = match sort.column {
            Column::Name => Ordering::Equal,
            Column::Size => self
                .size
                .cmp(&other.size)
                .then_with(name)
                .then_with(|| left.cmp(right)),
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

#[test]
fn indexed_order_matches_full_sort_across_metadata_and_filters() {
    fn check(sort: Sort, extra: &[u8]) {
        let mut listing = Entries::default();
        for (name, kind) in [
            (b"item2".as_slice(), Kind::File),
            (b".item0", Kind::File),
            (b"item4", Kind::Directory),
            (b"item1", Kind::File),
            (b"item\xff", Kind::Link),
            (extra, Kind::File),
        ] {
            let id = listing.push(OsStr::from_bytes(name), kind).unwrap();
            if kind == Kind::File {
                listing.set_metadata(id, 17, Some(99));
            }
        }
        for (hidden, query) in [(true, ""), (false, "ITEM"), (true, "")] {
            listing.view(sort, hidden, query);
            let mut full: Vec<_> = listing.all().collect();
            full.sort_unstable_by(|a, b| {
                listing
                    .get(*a)
                    .unwrap()
                    .compare(listing.get(*b).unwrap(), &listing.names, sort)
            });
            if !hidden {
                full.retain(|id| listing.name(*id).unwrap() != ".item0");
            }
            assert_eq!(listing.visible(), full);
            if !hidden {
                let item = listing.find("item2".as_ref()).unwrap();
                listing.set_metadata(item, 3, None);
            }
        }
    }

    // Exercise strict byte order, duplicate names and natural-order mismatches.
    for extra in [b"item3".as_slice(), b"item1", b"item10"] {
        for column in [Column::Name, Column::Size, Column::Modified, Column::Type] {
            for descending in [false, true] {
                for folders_first in [false, true] {
                    let sort = Sort {
                        column,
                        descending,
                        folders_first,
                    };
                    check(sort, extra);
                }
            }
        }
    }
}

#[test]
fn one_final_sort_matches_a_sort_after_every_metadata_batch() {
    let sort = Sort {
        column: Column::Modified,
        descending: false,
        folders_first: true,
    };
    let build = |every_batch: bool| {
        let mut listing = Entries::default();
        let ids: Vec<_> = (0..40)
            .map(|index| {
                let kind = if index % 7 == 0 {
                    Kind::Directory
                } else {
                    Kind::File
                };
                listing.push(format!("n{index}").as_ref(), kind).unwrap()
            })
            .collect();
        listing.view(sort, true, "");
        for (batch, chunk) in ids.chunks(8).enumerate() {
            for (position, id) in chunk.iter().enumerate() {
                // Ties on size and time are broken by name.
                let stamp = i64::try_from((batch * 8 + position) % 5).unwrap();
                listing.set_metadata(*id, stamp as u64 % 3, Some(stamp));
            }
            if every_batch {
                listing.view(sort, true, "");
            }
        }
        listing.view(sort, true, "");
        listing.visible().to_vec()
    };
    assert_eq!(build(true), build(false));
}

#[test]
fn a_listing_ordered_by_its_worker_shows_what_the_window_would_sort() {
    use std::fmt::Write;

    let fill = || {
        let mut listing = Entries::default();
        let mut name = String::new();
        for index in 0..300_u32 {
            let kind = if index % 5 == 0 {
                Kind::Directory
            } else {
                Kind::File
            };
            name.clear();
            write!(name, "Item {}", index.wrapping_mul(7919) % 301).unwrap();
            let id = listing.push(name.as_ref(), kind).unwrap();
            listing.set_metadata(id, u64::from(index % 13), Some(i64::from(index % 7)));
        }
        listing
    };

    for column in [Column::Name, Column::Size, Column::Modified, Column::Type] {
        let sort = Sort {
            column,
            ..Sort::default()
        };
        let (mut ahead, mut late) = (fill(), fill());
        ahead.order(sort);
        assert!(ahead.sort == Some(sort) && ahead.names_indexed);
        ahead.view(sort, false, "1");
        late.view(sort, false, "1");
        assert_eq!(ahead.visible(), late.visible());

        // Remembered folder sizes only move rows when the size decides their place.
        let mut previous = fill();
        let folder = previous.all().next().unwrap();
        previous.set_directory_size(folder, Some(1 << 40));
        ahead.inherit_directory_sizes(&previous);
        assert_eq!(ahead.sort.is_none(), column == Column::Size);
        late.inherit_directory_sizes(&previous);
        late.sort = None;
        ahead.view(sort, true, "");
        late.view(sort, true, "");
        assert_eq!(ahead.visible(), late.visible());
    }
}
