use files_core::{Entries, EntryId, Sort};

/// Adds a stand-in for a new item and returns it with its row in the sorted, visible listing.
/// The editor opens at that row; the real entry arrives from the directory watch after the
/// stand-in is removed, and takes its place under the current sort.
pub(super) fn place_new(
    entries: &mut Entries,
    name: &str,
    kind: files_core::Kind,
    sort: Sort,
    hidden: bool,
    filter: &str,
    folders_only: bool,
) -> Option<(EntryId, usize)> {
    let id = entries.push(name.as_ref(), kind)?;
    entries.view(sort, hidden, filter);
    if folders_only {
        entries.retain_folders();
    }

    let row = entries.visible().iter().position(|&entry| entry == id);

    entries.clear_selection();

    match row {
        Some(row) => {
            entries.select(id, false);
            Some((id, row))
        }
        None => {
            entries.remove(id);
            entries.view(sort, hidden, filter);
            if folders_only {
                entries.retain_folders();
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_core::Kind;

    fn listing() -> Entries {
        let mut entries = Entries::default();
        for (name, kind) in [
            ("alpha", Kind::Directory),
            ("zeta", Kind::Directory),
            ("apple.txt", Kind::File),
            ("zebra.txt", Kind::File),
        ] {
            entries.push(name.as_ref(), kind).unwrap();
        }
        entries.view(Sort::default(), false, "");
        entries
    }

    fn names(entries: &Entries) -> Vec<String> {
        entries
            .visible()
            .iter()
            .map(|&id| entries.name(id).unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn new_folder_takes_its_sorted_place_among_folders_not_the_top() {
        let mut entries = listing();
        let (id, row) = place_new(
            &mut entries,
            "New folder",
            Kind::Directory,
            Sort::default(),
            false,
            "",
            false,
        )
        .unwrap();

        assert_eq!(row, 1, "{:?}", names(&entries));
        assert_eq!(entries.visible()[row], id);
        assert!(entries.selection().eq([id]));
    }

    #[test]
    fn new_file_goes_after_the_folders_at_its_name_order() {
        let mut entries = listing();
        let (id, row) = place_new(
            &mut entries,
            "New file",
            Kind::File,
            Sort::default(),
            false,
            "",
            false,
        )
        .unwrap();

        assert_eq!(row, 3, "{:?}", names(&entries));
        assert_eq!(entries.visible()[row], id);
    }

    #[test]
    fn removing_the_stand_in_restores_the_listing() {
        let mut entries = listing();
        let before = names(&entries);
        let (id, _) = place_new(
            &mut entries,
            "New folder",
            Kind::Directory,
            Sort::default(),
            false,
            "",
            false,
        )
        .unwrap();
        entries.remove(id);
        entries.view(Sort::default(), false, "");

        assert_eq!(names(&entries), before);
    }

    #[test]
    fn place_new_preserves_active_filter_and_drops_hidden_placeholder() {
        let mut entries = listing();
        entries.view(Sort::default(), false, "zeta");
        assert_eq!(names(&entries), ["zeta"]);

        let placed = place_new(
            &mut entries,
            "New folder",
            Kind::Directory,
            Sort::default(),
            false,
            "zeta",
            false,
        );
        assert!(placed.is_none());
        assert_eq!(names(&entries), ["zeta"]);
    }
}
