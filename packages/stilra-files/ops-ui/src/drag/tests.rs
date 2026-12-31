#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use files_core::{Entries, Kind, Sort};

use super::Press;

fn entries_ab() -> (Entries, files_core::EntryId, files_core::EntryId) {
    let mut entries = Entries::default();
    let a = entries.push("a.txt".as_ref(), Kind::File).unwrap();
    let b = entries.push("b.txt".as_ref(), Kind::File).unwrap();
    entries.view(Sort::default(), false, "");
    (entries, a, b)
}

#[test]
fn release_rejects_stale_row_after_entry_removal() {
    let (mut entries, a, b) = entries_ab();
    assert_eq!(entries.visible(), &[a, b]);

    let press = Press {
        at: (10, 10),
        serial: 1,
        entry: a,
        generation: 7,
        click_on_release: true,
    };

    // Before mutation, releasing on row 0 hits `a`.
    assert_eq!(press.release_row(7, Some(0), &entries), Some(0));

    // Removing `a` shifts `b` into row 0. Releasing on row 0 MUST NOT click `b`.
    entries.remove(a);
    assert_eq!(entries.visible(), &[b]);
    assert_eq!(press.release_row(7, Some(0), &entries), None);
}

#[test]
fn drag_follows_moved_entry_and_aborts_if_removed_or_generation_changed() {
    let (mut entries, a, b) = entries_ab();
    let press_b = Press {
        at: (10, 40),
        serial: 2,
        entry: b,
        generation: 3,
        click_on_release: true,
    };
    assert_eq!(press_b.drag_row(3, &entries), Some(1));

    // Removing `a` shifts `b` from row 1 to row 0: drag still resolves `b` at row 0.
    entries.remove(a);
    assert_eq!(press_b.drag_row(3, &entries), Some(0));

    // Generation change invalidates the press.
    assert_eq!(press_b.drag_row(4, &entries), None);

    // Removing `b` aborts the drag cleanly instead of indexing another row.
    entries.remove(b);
    assert_eq!(press_b.drag_row(3, &entries), None);
}
