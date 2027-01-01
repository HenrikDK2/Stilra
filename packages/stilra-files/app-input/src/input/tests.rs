#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use files_core::{Entries, Kind, Sort};

use super::Input;

#[test]
fn double_click_rejects_different_entry_at_same_row_and_generation_change() {
    let mut entries = Entries::default();
    let a = entries.push("a.txt".as_ref(), Kind::File).unwrap();
    let b = entries.push("b.txt".as_ref(), Kind::File).unwrap();
    entries.view(Sort::default(), false, "");

    let mut input = Input::default();
    let within = |prev: u32, cur: u32| cur.wrapping_sub(prev) <= 500;

    // First click on `a` at generation 1, t=100.
    assert!(!input.take_double_click(a, 1, 100, within));
    input.last_click = Some((a, 1, 100));

    // List mutates (`a` removed, `b` moves into row 0). Second click at t=200 hits `b` -> MUST NOT double-click.
    entries.remove(a);
    assert_eq!(entries.visible()[0], b);
    assert!(!input.take_double_click(b, 1, 200, within));

    // First click on `b` at generation 1, t=300; navigation changes generation to 2 -> MUST NOT double-click.
    input.last_click = Some((b, 1, 300));
    assert!(!input.take_double_click(b, 2, 350, within));

    // Genuine double-click on same entry + same generation within threshold -> opens!
    input.last_click = Some((b, 2, 400));
    assert!(input.take_double_click(b, 2, 550, within));
}
