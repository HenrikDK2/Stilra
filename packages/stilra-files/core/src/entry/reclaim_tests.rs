use super::{Column, Entries, Entry, EntryId, Kind, Sort};

fn listing() -> Entries {
    let mut entries = Entries::default();
    for index in 0..2048 {
        entries.push(format!("file-{index}").as_ref(), Kind::File);
    }
    entries.view(Sort::default(), false, "");
    entries
}

#[test]
fn repeated_directory_churn_releases_metadata_without_losing_live_state() {
    let mut entries = listing();
    let kept: Vec<_> = entries.all().take(16).collect();
    let selected = kept[7];
    entries.select(selected, false);
    entries.set_metadata(selected, 42, Some(99));
    let doomed: Vec<_> = entries.all().skip(16).collect();
    for id in doomed {
        entries.remove(id);
    }

    for cycle in 0..8192 {
        let id = entries
            .push(format!("transient-{cycle}").as_ref(), Kind::File)
            .unwrap();
        entries.remove(id);
    }
    entries.view(Sort::default(), false, "");

    assert_eq!(entries.all().collect::<Vec<_>>(), kept);
    assert_eq!(entries.selection().collect::<Vec<_>>(), [selected]);
    assert_eq!(entries.name(selected).unwrap(), "file-7");
    assert_eq!(entries.size(selected), Some(42));
    assert_eq!(entries.modified(selected), Some(99));
    assert_eq!(entries.find("file-7".as_ref()), Some(selected));
    assert_eq!(entries.visible(), kept);
    assert!(
        entries.entries.capacity() < 4096,
        "deleted metadata retained: live={} records={} capacity={} record_bytes={}",
        entries.len(),
        entries.entries.len(),
        entries.entries.capacity(),
        size_of::<Entry>()
    );
}

#[test]
fn late_entry_results_cannot_change_survivors_or_new_files_after_reclamation() {
    let mut entries = listing();
    let old: Vec<_> = entries.all().collect();
    let survivor = old[2047];
    entries.select(survivor, false);
    for &id in &old[..2047] {
        entries.remove(id);
    }

    let fresh = entries
        .push("new-folder".as_ref(), Kind::Directory)
        .unwrap();
    entries.set_directory_size(fresh, Some(123));
    entries.set_metadata(survivor, 17, Some(23));
    for &removed in &[old[0], old[1024], old[2046]] {
        entries.set_metadata(removed, 999, Some(888));
        entries.set_kind(removed, Kind::Directory);
        entries.set_directory_size(removed, Some(777));
        entries.set_directory_size_in_place(removed, Some(666));
        entries.reset_directory_size(removed);
        entries.remove(removed);
        assert!(entries.name(removed).is_none());
        assert!(entries.kind(removed).is_none());
        assert!(entries.size(removed).is_none());
    }

    entries.view(
        Sort {
            column: Column::Size,
            ..Sort::default()
        },
        false,
        "",
    );
    assert_eq!(entries.visible(), [fresh, survivor]);
    assert_eq!(entries.size(fresh), Some(123));
    assert_eq!(entries.size(survivor), Some(17));
    assert_eq!(entries.modified(survivor), Some(23));
    assert_eq!(entries.kind(survivor), Some(Kind::File));
    assert_eq!(entries.selection().collect::<Vec<_>>(), [survivor]);
    assert_eq!(entries.find("new-folder".as_ref()), Some(fresh));
    assert!(!old.contains(&fresh));
}

#[test]
fn insertion_cursors_continue_past_reclaimed_records_and_include_new_arrivals() {
    let mut entries = listing();
    let old: Vec<_> = entries.all().collect();
    let cursor = entries.indexed_from(0).nth(1800).unwrap().0;
    for &id in &old[..1700] {
        entries.remove(id);
    }
    let fresh = entries.push("new-file".as_ref(), Kind::File).unwrap();
    let remaining: Vec<_> = entries.indexed_from(cursor).map(|(_, id)| id).collect();
    let expected: Vec<_> = old[1800..].iter().copied().chain([fresh]).collect();
    assert_eq!(remaining, expected);
    assert_eq!(entries.indexed_from(cursor).next().unwrap().0, cursor);
}

#[test]
fn interleaved_reclamation_keeps_indexes_ready_for_incremental_updates() {
    let mut entries = Entries::default();
    for index in 0..2048 {
        let id = entries
            .push(format!("folder-{index:04}").as_ref(), Kind::Directory)
            .unwrap();
        if index < 2047 {
            entries.set_directory_size(id, Some(index + 10));
        }
    }
    let sort = Sort {
        column: Column::Size,
        ..Sort::default()
    };
    entries.view(sort, false, "");
    let old: Vec<_> = entries.all().collect();
    let selected = old[2047];
    entries.select(selected, false);
    let mut kept = Vec::new();
    for (index, &id) in old.iter().enumerate() {
        if index % 4 == 3 {
            kept.push(id);
        } else {
            entries.remove(id);
        }
    }

    assert!(entries.entries.len() < old.len());
    assert_eq!(entries.visible(), kept);
    assert_eq!(entries.find("folder-1023".as_ref()), Some(old[1023]));
    assert_eq!(entries.selection().collect::<Vec<_>>(), [selected]);
    assert_eq!(
        entries.set_directory_size(selected, Some(0)),
        Some((511, 0))
    );
    kept.rotate_right(1);
    assert_eq!(entries.visible(), kept);

    let fresh = entries
        .push("new-folder".as_ref(), Kind::Directory)
        .unwrap();
    assert_eq!(entries.find("new-folder".as_ref()), Some(fresh));
    assert_eq!(entries.set_directory_size(fresh, Some(5)), None);
    entries.view(sort, false, "");
    kept.insert(1, fresh);
    assert_eq!(entries.visible(), kept);
    entries.retain_visible(|name, _| name == "new-folder" || name == "folder-1023");
    assert_eq!(entries.visible(), [fresh, old[1023]]);
    entries.select_range(0, 1);
    assert_eq!(entries.selection().collect::<Vec<_>>(), [old[1023], fresh]);
}

#[test]
fn exhausted_insertion_ids_never_wrap_or_alias_an_existing_entry() {
    let mut entries = Entries {
        next_id: u64::from(u32::MAX),
        ..Entries::default()
    };
    let last = entries.push("last".as_ref(), Kind::File).unwrap();
    assert_eq!(last, EntryId(u32::MAX));
    assert!(entries.push("overflow".as_ref(), Kind::File).is_none());
    assert_eq!(entries.name(last).unwrap(), "last");
    assert_eq!(entries.len(), 1);
}

#[test]
fn shrinking_filtered_list_releases_indexes_and_preserves_duplicate_names() {
    let mut entries = Entries::default();
    let first = entries.push("duplicate".as_ref(), Kind::Directory).unwrap();
    let mut removed = Vec::new();
    for index in 0..8192 {
        let name = format!("temporary-{index:04}");
        removed.push(entries.push(name.as_ref(), Kind::File).unwrap());
    }
    let last = entries.push("duplicate".as_ref(), Kind::File).unwrap();
    entries.view(Sort::default(), true, "");
    entries.view(Sort::default(), true, "duplicate");
    for id in removed.into_iter().rev() {
        entries.remove(id);
    }

    assert!(entries.by_name.capacity() <= 2048);
    assert!(entries.ordered.capacity() <= 2048);
    assert!(entries.visible.capacity() <= 2048);
    assert_eq!(entries.visible(), [first, last]);

    entries.remove(first);
    assert_eq!(entries.find("duplicate".as_ref()), Some(last));
    assert_eq!(entries.name(last).unwrap(), "duplicate");
    let renamed = entries.push("renamed".as_ref(), Kind::File).unwrap();
    entries.remove(last);
    entries.view(Sort::default(), true, "");
    assert_eq!(entries.visible(), [renamed]);
    assert!(entries.find("duplicate".as_ref()).is_none());
}

#[test]
fn removing_a_batch_leaves_what_single_removals_leave() {
    let fill = || {
        let mut listing = Entries::default();
        for index in 0..4000_u32 {
            let name = format!("n{:04}", index.wrapping_mul(7919) % 4001);
            listing.push(name.as_ref(), Kind::File).unwrap();
        }
        listing.view(Sort::default(), true, "");
        listing
    };

    for keep in [2, 3, 1000] {
        let (mut batch, mut single) = (fill(), fill());
        let gone: Vec<_> = batch
            .visible()
            .iter()
            .enumerate()
            .filter_map(|(row, &id)| (row % keep != 0).then_some(id))
            .collect();
        for listing in [&mut batch, &mut single] {
            listing.select(gone[0], true);
        }

        batch.remove_all(&gone);
        for &id in &gone {
            single.remove(id);
        }
        // A second removal of the same rows changes nothing.
        batch.remove_all(&gone);

        assert_eq!(batch.len(), single.len());
        assert_eq!(batch.visible(), single.visible());
        assert_eq!(batch.selection().count(), 0);
        assert!(gone.iter().all(|&id| batch.name(id).is_none()));
        for id in single.all() {
            let name = single.name(id).unwrap();
            assert_eq!((batch.name(id), batch.find(name)), (Some(name), Some(id)));
        }
    }
}
