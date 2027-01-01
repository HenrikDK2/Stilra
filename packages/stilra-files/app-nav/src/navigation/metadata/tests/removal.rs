#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::{collections::HashMap, ffi::OsString};

use files_core::{Column, Entries, Kind, Sort};
use files_ops::listing::Metadata;
use stilra_app::Size;

use crate::app::{
    filter::Focus,
    layout::Layout,
    list::List,
    navigation::metadata::apply::{BatchContext, apply_metadata_rows},
};

fn meta(size: u64, modified: Option<i64>, kind: Kind) -> Metadata {
    Metadata {
        size,
        modified,
        kind,
    }
}

#[test]
fn apply_metadata_rows_pure_zip_deletion_preserves_order_settled_sizes_and_viewport() {
    let sort = Sort {
        column: Column::Size,
        descending: true,
        folders_first: true,
    };
    let mut entries = Entries::default();
    let dir_a = entries.push("AlphaDir".as_ref(), Kind::Directory).unwrap();
    let dir_b = entries.push("BetaDir".as_ref(), Kind::Directory).unwrap();
    entries.set_metadata(dir_a, 0, Some(100));
    entries.set_metadata(dir_b, 0, Some(100));
    entries.set_directory_size(dir_a, Some(1_000));
    entries.set_directory_size(dir_b, Some(500));

    for i in 0..80 {
        let name = if i == 35 {
            "archive.zip".to_owned()
        } else {
            format!("tied-{i:02}.dat")
        };
        let id = entries.push(name.as_ref(), Kind::File).unwrap();
        let size = if i < 20 {
            9_000
        } else if i < 60 {
            4_096
        } else {
            512
        };
        entries.set_metadata(id, size, Some(500));
    }
    entries.view(sort, false, "");

    // Reset the measured size and verify the new order before removing the archive.
    assert_eq!(&entries.visible()[..2], &[dir_a, dir_b]);
    assert_eq!(entries.size(dir_b), Some(500));
    entries.reset_directory_size(dir_b);
    entries.set_directory_size(dir_b, Some(50_000));
    entries.view(sort, false, "");
    assert_eq!(entries.size(dir_b), Some(50_000));
    assert_eq!(&entries.visible()[..2], &[dir_b, dir_a]);

    let layout = Layout::initial(Size::new(1240, 780), 200, Default::default(), None, None);
    let mut list = List::default();
    list.entries = entries;
    list.scroll = 300;
    list.sync_scroller(layout);

    let zip_id = list.entries.find("archive.zip".as_ref()).unwrap();
    let before: Vec<_> = list.entries.visible().to_vec();
    let expected: Vec<_> = before.iter().copied().filter(|&id| id != zip_id).collect();
    let focus_row = before.iter().position(|&id| id == zip_id).unwrap() + 1;
    let focus_id = before[focus_row];
    list.cursor = Some(focus_row);
    list.anchor = Some(focus_row);

    let focus = Focus::capture(&list);
    let visible_rows = HashMap::new();
    let outcome = apply_metadata_rows(
        &mut list.entries,
        vec![(OsString::from("archive.zip"), None)],
        BatchContext {
            column: sort.column,
            change: true,
            scanning: false,
            size_settled: true,
            visible_rows: &visible_rows,
        },
        |_| {},
        |_, _, _| {},
    );
    assert!(outcome.removed);
    assert!(
        !outcome.reorder,
        "pure deletion must not re-sort settled list"
    );

    list.finish_removal(layout, focus);
    assert_eq!(list.entries.visible(), expected.as_slice());
    assert_eq!(list.scroll, 300);
    assert_eq!(
        list.cursor
            .and_then(|row| list.entries.visible().get(row).copied()),
        Some(focus_id)
    );
}

#[test]
fn apply_metadata_rows_directory_deletion_invalidates_without_spurious_reorder() {
    use crate::app::navigation::metadata::apply::RowEvent;
    let sort = Sort {
        column: Column::Size,
        ..Sort::default()
    };
    let mut entries = Entries::default();
    let dir = entries.push("gone".as_ref(), Kind::Directory).unwrap();
    entries.set_directory_size(dir, Some(500));
    entries.view(sort, false, "");

    let mut invalidated = Vec::new();
    let visible_rows = HashMap::new();
    let outcome = apply_metadata_rows(
        &mut entries,
        vec![(OsString::from("gone"), None)],
        BatchContext {
            column: sort.column,
            change: true,
            scanning: false,
            size_settled: false,
            visible_rows: &visible_rows,
        },
        |event| {
            if let RowEvent::Invalidate {
                id, folder: true, ..
            } = event
            {
                invalidated.extend(id);
            }
        },
        |_, _, _| {},
    );
    assert_eq!(invalidated, vec![dir]);
    assert!(outcome.removed);
    assert!(
        !outcome.reorder,
        "deleting a directory must not trigger a re-sort"
    );
}

#[test]
fn apply_metadata_rows_directory_reset_reorders_and_allows_subsequent_resize() {
    let sort = Sort {
        column: Column::Size,
        ..Sort::default()
    };
    let mut entries = Entries::default();
    let alpha = entries.push("alpha".as_ref(), Kind::Directory).unwrap();
    let beta = entries.push("beta".as_ref(), Kind::Directory).unwrap();
    entries.set_directory_size(alpha, Some(100));
    entries.set_directory_size(beta, Some(200));
    entries.view(sort, false, "");
    assert_eq!(entries.visible(), &[alpha, beta]);

    let visible_rows = HashMap::new();
    let outcome = apply_metadata_rows(
        &mut entries,
        vec![(
            OsString::from("alpha"),
            Some(meta(0, Some(9), Kind::Directory)),
        )],
        BatchContext {
            column: sort.column,
            change: true,
            scanning: false,
            size_settled: false,
            visible_rows: &visible_rows,
        },
        |_| {},
        |_, _, _| {},
    );
    assert!(
        outcome.reorder,
        "clearing a measured directory size under Column::Size must reorder"
    );
    assert_eq!(entries.size(alpha), None);
    entries.view(sort, false, "");
    assert_eq!(entries.visible(), &[beta, alpha]);

    // Because `view` restored `entries.sort`, the next measured size still reorders live.
    assert_eq!(entries.set_directory_size(alpha, Some(50)), Some((1, 0)));
    assert_eq!(entries.visible(), &[alpha, beta]);
}

#[test]
fn apply_metadata_rows_create_and_active_key_change_reorder() {
    let mut entries = Entries::default();
    let file = entries.push("a.zip".as_ref(), Kind::File).unwrap();
    entries.set_metadata(file, 4_096, Some(500));
    entries.view(
        Sort {
            column: Column::Size,
            ..Sort::default()
        },
        false,
        "",
    );
    let visible_rows = HashMap::new();
    let run = |entries: &mut Entries, col, rows| {
        apply_metadata_rows(
            entries,
            rows,
            BatchContext {
                column: col,
                change: true,
                scanning: false,
                size_settled: false,
                visible_rows: &visible_rows,
            },
            |_| {},
            |_, _, _| {},
        )
    };

    // Unchanged sort key does not reorder.
    let same = run(
        &mut entries,
        Column::Size,
        vec![(
            OsString::from("a.zip"),
            Some(meta(4_096, Some(600), Kind::File)),
        )],
    );
    assert!(!same.reorder && !same.removed);

    // Active sort key change reorders.
    let resized = run(
        &mut entries,
        Column::Size,
        vec![(
            OsString::from("a.zip"),
            Some(meta(8_192, Some(600), Kind::File)),
        )],
    );
    assert!(resized.reorder);

    // File creation reorders.
    let created = run(
        &mut entries,
        Column::Name,
        vec![(OsString::from("b.txt"), Some(meta(1, Some(1), Kind::File)))],
    );
    assert!(created.reorder);
}

#[test]
fn settled_watch_refresh_keeps_measured_order() {
    let mut entries = Entries::default();
    let dir = entries.push("alpha".as_ref(), Kind::Directory).unwrap();
    entries.set_directory_size(dir, Some(99));
    entries.view(
        Sort {
            column: Column::Size,
            ..Default::default()
        },
        false,
        "",
    );
    let outcome = apply_metadata_rows(
        &mut entries,
        vec![("alpha".into(), Some(meta(0, Some(12), Kind::Directory)))],
        BatchContext {
            column: Column::Size,
            change: true,
            scanning: false,
            size_settled: true,
            visible_rows: &HashMap::new(),
        },
        |event| {
            assert!(!matches!(
                event,
                super::apply::RowEvent::Invalidate { folder: true, .. }
            ))
        },
        |_, _, _| {},
    );
    assert!(!outcome.reorder);
    assert_eq!(entries.size(dir), Some(99));
    assert!(!entries.needs_directory_size(dir));
}
