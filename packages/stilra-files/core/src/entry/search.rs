//! Search rows share selection and presentation with a listing, with native path identity.

use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
};

use super::{Entries, Entry, EntryId, Kind, Sort, UNKNOWN_SIZE, UNKNOWN_TIME};

pub struct SearchRow {
    pub path: PathBuf,
    pub kind: Kind,
    pub size: Option<u64>,
    pub modified: Option<i64>,
}

impl Entries {
    /// Replace a ranked snapshot, keeping IDs and selection for surviving native paths.
    pub fn replace_search(&mut self, rows: Vec<SearchRow>, sort: Option<Sort>) -> io::Result<()> {
        let count = u64::try_from(rows.len()).unwrap_or(u64::MAX);
        if count > u64::from(u32::MAX) + 1 - self.next_id {
            return Err(io::Error::other("Search entry identities are exhausted"));
        }

        debug_assert_eq!(self.live, self.search_paths.len());
        let mut previous: HashMap<_, _> = self
            .search_paths
            .drain()
            .map(|(id, path)| (path, id))
            .collect();
        self.search_order.clear();
        for row in rows {
            let id = if let Some(id) = previous.remove(&row.path) {
                self.set_kind(id, row.kind);
                id
            } else {
                // The new ID range was checked before changing the view.
                let id = EntryId(self.next_id as u32);
                self.next_id += 1;
                self.live += 1;
                self.entries.push(Entry {
                    size: UNKNOWN_SIZE,
                    modified: UNKNOWN_TIME,
                    id,
                    start: 0,
                    length: 1,
                    kind: row.kind,
                    directory_measured: false,
                    from_search: true,
                });
                id
            };

            if let Some(size) = row.size {
                self.set_metadata(id, size, row.modified);
            }

            self.search_paths.insert(id, row.path);
            self.search_order.push(id);
        }

        let removed: Vec<_> = previous.into_values().collect();
        self.remove_all(&removed);
        self.order_search(sort);
        Ok(())
    }

    pub fn order_search(&mut self, sort: Option<Sort>) {
        let mut visible = std::mem::take(&mut self.visible);
        visible.clone_from(&self.search_order);
        if let Some(sort) = sort {
            visible.sort_by(|&left, &right| {
                let a = self.get(left).expect("live search entry");
                let b = self.get(right).expect("live search entry");
                let left = self.name(left).expect("search entry has a basename");
                let right = self.name(right).expect("search entry has a basename");
                a.compare_names(b, left, right, sort)
            });
        }

        self.visible = visible;
    }

    pub fn hide_search_dot_entries(&mut self, root: &Path) {
        let hidden: Vec<_> = self
            .search_paths
            .iter()
            .filter_map(|(&id, path)| {
                let relative = path.strip_prefix(root).ok()?;
                relative
                    .components()
                    .any(|part| part.as_os_str().as_encoded_bytes().starts_with(b"."))
                    .then_some(id)
            })
            .collect();
        self.remove_all(&hidden);
    }

    /// The absolute source of this record. Only ordinary local rows are relative to the folder.
    pub fn path(&self, folder: &Path, id: EntryId) -> Option<PathBuf> {
        if let Some(path) = self.search_path(id) {
            return Some(path.to_owned());
        }
        Some(folder.join(self.name(id)?))
    }

    pub fn search_path(&self, id: EntryId) -> Option<&Path> {
        self.search_paths.get(&id).map(PathBuf::as_path)
    }

    pub fn search_parent(&self, id: EntryId, root: &Path) -> Option<&Path> {
        let parent = self.search_path(id)?.parent()?;
        let relative = parent.strip_prefix(root).unwrap_or(parent);
        Some(if relative.as_os_str().is_empty() {
            Path::new(".")
        } else {
            relative
        })
    }
}

#[cfg(test)]
#[test]
fn ranked_updates_keep_selection_on_its_native_path() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    let parent = Path::new("/work");
    let name = |byte| {
        OsStr::from_bytes(if byte == 0xfe {
            b"report\xfe"
        } else {
            b"report\xff"
        })
    };
    let first = parent.join("a").join(name(0xfe));
    let second = parent.join("b").join(name(0xff));
    let row = |path: PathBuf| SearchRow {
        path,
        kind: Kind::File,
        size: Some(5),
        modified: Some(1),
    };
    let mut listing = Entries::default();
    listing
        .replace_search(vec![row(first.clone()), row(second.clone())], None)
        .unwrap();
    let selected = listing.visible()[1];
    assert_eq!(listing.name(selected).unwrap().to_string_lossy(), "report�");

    listing.select(selected, false);
    listing
        .replace_search(vec![row(second.clone()), row(first.clone())], None)
        .unwrap();
    assert_eq!(listing.visible()[0], selected);
    assert_eq!(
        listing.search_parent(selected, parent),
        Some(Path::new("b"))
    );
    assert_eq!(listing.path(parent, selected).unwrap(), second);
    assert!(listing.selected(selected));
    listing.replace_search(vec![row(first)], None).unwrap();
    assert_eq!(listing.path(parent, selected), None);
    assert_eq!(listing.selection().count(), 0);
}
