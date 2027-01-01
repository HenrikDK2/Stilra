use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

use files_core::{Entries, EntryId};
use files_ops::devices::LocalShare;

#[derive(Clone, Copy)]
pub struct RowMarks<'a> {
    folder: &'a Path,
    cut: &'a HashMap<PathBuf, HashSet<OsString>>,
    shares: &'a [LocalShare],
}

impl<'a> RowMarks<'a> {
    pub fn new(
        folder: &'a Path,
        cut: &'a HashMap<PathBuf, HashSet<OsString>>,
        shares: &'a [LocalShare],
    ) -> Self {
        Self {
            folder,
            cut,
            shares,
        }
    }

    fn location<'row>(
        &'row self,
        entries: &'row Entries,
        id: EntryId,
    ) -> Option<(&'row Path, &'row OsStr)> {
        if let Some(path) = entries.search_path(id) {
            return path.parent().zip(path.file_name());
        }
        Some((self.folder, entries.name(id)?))
    }

    pub fn has_cut(&self, searching: bool) -> bool {
        if searching {
            self.cut
                .keys()
                .any(|parent| parent.starts_with(self.folder))
        } else {
            self.cut.contains_key(self.folder)
        }
    }

    pub(super) fn dimmed(&self, entries: &Entries, id: EntryId) -> bool {
        self.location(entries, id).is_some_and(|(folder, name)| {
            self.cut.get(folder).is_some_and(|set| set.contains(name))
        })
    }

    pub fn shared(&self, entries: &Entries, id: EntryId) -> bool {
        self.location(entries, id).is_some_and(|(folder, name)| {
            self.shares.iter().any(|share| {
                share.path.parent() == Some(folder) && share.path.file_name() == Some(name)
            })
        })
    }
}

#[cfg(test)]
#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn nested_marks_follow_the_native_path_of_each_search_row() {
    use files_core::{Kind, SearchRow};

    let folder = Path::new("/work");
    let nested = folder.join("a/notes");
    let paths = [&nested, &folder.join("b/notes"), &folder.join("notes")];
    let mut listing = Entries::default();
    listing
        .replace_search(
            paths
                .iter()
                .map(|&path| SearchRow {
                    path: path.clone(),
                    kind: Kind::Directory,
                    size: None,
                    modified: None,
                })
                .collect(),
            None,
        )
        .unwrap();

    let cut = HashMap::from([(folder.join("a"), HashSet::from(["notes".into()]))]);
    let shares = [LocalShare {
        name: "work-notes".into(),
        path: nested,
    }];
    let marks = RowMarks::new(folder, &cut, &shares);
    assert!(marks.has_cut(true));
    assert!(!marks.has_cut(false));
    let decorations: Vec<_> = listing
        .visible()
        .iter()
        .map(|&id| (marks.dimmed(&listing, id), marks.shared(&listing, id)))
        .collect();
    assert_eq!(decorations, [(true, true), (false, false), (false, false)]);
}
